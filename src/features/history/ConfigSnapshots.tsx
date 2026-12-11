import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { ChangePreview, ConfigChange, ConfigContent, ConfigEdit, ConfigRecord, FileDiff, MergeChoice, MergeReport, MergeResolution, RecoveryReport, SnapshotRecord } from '../../lib/contracts';

const statuses: Record<string, string> = { unchanged: 'Без изменений', modified: 'Изменён', added: 'Добавлен', removed: 'Удалён', permissions: 'Изменены права', symlink: 'Симлинк', unreadable: 'Не прочитан' };
const mergeStatuses: Record<string, string> = { ready: 'Готово к переносу', conflict: 'Требует выбора', unchanged: 'Без изменений', compare: 'Только сравнение', updated_removed: 'Удалён в обновлении' };
const choiceNames: Record<MergeChoice, string> = { personal: 'Оставить текущую правку', updated: 'Взять версию обновления', base: 'Оставить как в базе' };
const mode = (value: number | null) => value === null ? 'нет' : value.toString(8).padStart(3, '0');
type Comparison = { snapshot: SnapshotRecord; files: FileDiff[] | null; error?: string };
type MergeChoices = Record<string, (MergeChoice | null)[]>;

function initialMergeChoices(report: MergeReport): MergeChoices {
  const choices: MergeChoices = {};
  for (const file of report.files) {
    if (file.conflicts.length > 0) choices[file.path] = file.conflicts.map(() => null);
  }
  return choices;
}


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

function MergeDialog({ report, choices, setChoice, close, prepare, busy, error }: { report: MergeReport; choices: MergeChoices; setChoice: (path: string, id: number, choice: MergeChoice) => void; close: () => void; prepare: () => void; busy: boolean; error: string }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  const unresolved = report.files.some(file => file.conflicts.some(conflict => choices[file.path]?.[conflict.id] === null || choices[file.path]?.[conflict.id] === undefined));
  const transferable = report.files.some(file => file.status === 'ready' || file.status === 'conflict');
  return <dialog ref={dialog} className="snapshot-dialog" aria-label="Изменения после обновления" onCancel={event => { event.preventDefault(); if (!busy) close(); }}>
    <header><div><h2>Изменения после обновления</h2><p>База до правок / текущий файл / новая версия</p></div><button onClick={close} disabled={busy} aria-label="Закрыть перенос">Закрыть</button></header>
    <div className="comparison-body">
      <p className="history-note">Ничего не записывается сразу. После выбора откроется обычная проверка изменений, и только подтверждение применит файлы.</p>
      {error && <p role="alert">{error}</p>}
      {!transferable && <p className="history-note">Нет файлов, которые можно перенести автоматически. Доступно только сравнение.</p>}
      {report.files.map(file => <section className="file-comparison" key={file.path}>
        <div className="file-comparison-heading"><code>{file.path}</code><span>{mergeStatuses[file.status] || file.status}</span></div>
        {file.message && <p className="history-note">{file.message}</p>}
        {file.binary && <p className="history-note">Двоичный файл</p>}
        {file.diff && <><p className="history-note">Что будет перенесено в текущий файл</p><pre aria-label={`Перенос ${file.path}`}>{file.diff.split('\n').map((line, i) => <span key={i} className={line.startsWith('+') ? 'diff-add' : line.startsWith('-') ? 'diff-remove' : line.startsWith('@@') ? 'diff-hunk' : ''}>{line}{'\n'}</span>)}</pre></>}
        {file.conflicts.map(conflict => {
          const selected = choices[file.path]?.[conflict.id] ?? null;
          const group = `${file.path}-${conflict.id}`;
          return <section className="merge-conflict" key={conflict.id} aria-label={`Конфликт ${conflict.id + 1} в ${file.path}`}>
            <h3>Конфликт {conflict.id + 1}</h3>
            <div className="merge-columns">
              <div><span>База</span><pre>{conflict.base || 'Пусто'}</pre></div>
              <div><span>Текущий файл</span><pre>{conflict.personal || 'Пусто'}</pre></div>
              <div><span>После обновления</span><pre>{conflict.updated || 'Пусто'}</pre></div>
            </div>
            <div className="merge-choice" role="radiogroup" aria-label={`Вариант для конфликта ${conflict.id + 1}`}>
              {(['personal', 'updated', 'base'] as const).map(choice => <label key={choice}><input type="radio" name={group} value={choice} checked={selected === choice} disabled={busy} onChange={() => setChoice(file.path, conflict.id, choice)} />{choiceNames[choice]}</label>)}
            </div>
          </section>;
        })}
      </section>)}
      <div className="preview-actions"><button onClick={close} disabled={busy}>Отмена</button><button onClick={prepare} disabled={busy || unresolved || !transferable}>Подготовить перенос</button></div>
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
  const [mergeBaseId, setMergeBaseId] = useState<number | null>(null);
  const [mergeUpdatedId, setMergeUpdatedId] = useState<number | null>(null);
  const [mergeReport, setMergeReport] = useState<MergeReport | null>(null);
  const [mergeChoices, setMergeChoices] = useState<MergeChoices>({});
  const [mergeBusy, setMergeBusy] = useState(false);
  const [mergeError, setMergeError] = useState('');
  const [externalChanges, setExternalChanges] = useState<ConfigChange[]>([]);
  const scope = useRef(0);
  const comparisonRequest = useRef(0);

  async function load(epoch: number) {
    const [configs, snapshots] = await Promise.all([
      invoke<ConfigRecord[]>('list_configs', { appId }),
      invoke<SnapshotRecord[]>('list_snapshots', { appId }),
    ]);
    if (scope.current === epoch) {
      setData({ configs, snapshots });
      setMergeBaseId(current => current !== null && snapshots.some(snapshot => snapshot.id === current) ? current : snapshots[1]?.id ?? null);
      setMergeUpdatedId(current => current !== null && snapshots.some(snapshot => snapshot.id === current) ? current : snapshots[0]?.id ?? null);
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
    setMergeBaseId(null); setMergeUpdatedId(null); setMergeReport(null); setMergeChoices({}); setMergeError(''); setMergeBusy(false); setExternalChanges([]);
    void load(epoch).catch(err => { if (scope.current === epoch) setError(String(err)); });
    return () => { ++scope.current; ++comparisonRequest.current; };
  }, [appId]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    const refresh = () => {
      if (disposed) return;
      void load(scope.current).catch(err => { if (!disposed) setError(String(err)); });
    };
    const rescan = () => {
      invoke<ConfigChange[]>('scan_config_changes', { appId }).then(changes => {
        if (disposed) return;
        setExternalChanges(changes);
        if (changes.length > 0) refresh();
      }, () => {});
    };
    listen<ConfigChange[]>('configs-changed', event => {
      if (disposed) return;
      const relevant = event.payload.filter(change => change.app_id === appId);
      if (relevant.length > 0) {
        setExternalChanges(relevant);
        refresh();
      }
    }).then(fn => { if (disposed) fn(); else unlisten = fn; }, () => {});
    window.addEventListener('focus', rescan);
    return () => { disposed = true; unlisten?.(); window.removeEventListener('focus', rescan); };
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
      if (command === 'register_config') setPath(''); else { setLabel(''); setExternalChanges([]); }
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

  async function compareMerge() {
    if (mergeBaseId === null || mergeUpdatedId === null || mergeBaseId === mergeUpdatedId) return;
    const epoch = scope.current;
    setMergeBusy(true); setMergeError('');
    try {
      const report = await invoke<MergeReport>('merge_config_snapshots', { baseSnapshotId: mergeBaseId, updatedSnapshotId: mergeUpdatedId });
      if (scope.current !== epoch) return;
      setMergeReport(report);
      setMergeChoices(initialMergeChoices(report));
    } catch (err) { if (scope.current === epoch) setMergeError(String(err)); }
    finally { if (scope.current === epoch) setMergeBusy(false); }
  }

  function setMergeChoice(path: string, id: number, choice: MergeChoice) {
    setMergeChoices(current => ({ ...current, [path]: (current[path] ?? []).map((value, index) => index === id ? choice : value) }));
  }

  async function prepareMerge() {
    if (!mergeReport) return;
    const epoch = scope.current;
    setMergeBusy(true); setMergeError('');
    try {
      const resolutions: MergeResolution[] = mergeReport.files
        .filter(file => file.conflicts.length > 0)
        .map(file => ({ path: file.path, choices: (mergeChoices[file.path] ?? []).filter((choice): choice is MergeChoice => choice !== null) }));
      const next = await invoke<ChangePreview>('prepare_merge_changes', {
        baseSnapshotId: mergeReport.base_snapshot_id,
        updatedSnapshotId: mergeReport.updated_snapshot_id,
        resolutions,
      });
      if (scope.current !== epoch) return;
      setMergeReport(null);
      setPreview(next);
    } catch (err) { if (scope.current === epoch) setMergeError(String(err)); }
    finally { if (scope.current === epoch) setMergeBusy(false); }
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
    {externalChanges.length > 0 && <p className="history-note" role="status">Внешние изменения: {externalChanges.length}. Проверьте diff и обновите снимок.</p>}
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
    {data && data.snapshots.length >= 2 && <section className="merge-review" aria-label="Изменения после обновления">
      <h4>Изменения после обновления</h4>
      <p className="history-note">Сравниваются база до правок, текущий файл и снимок новой версии. Конфликты требуют ручного выбора.</p>
      <div className="merge-picker">
        <label>База до правок<select aria-label="Снимок базы" value={mergeBaseId ?? ''} onChange={event => setMergeBaseId(Number(event.target.value) || null)} disabled={mergeBusy}>
          {data.snapshots.map(snapshot => <option key={snapshot.id} value={snapshot.id}>{snapshot.label} · {new Date(snapshot.created_at).toLocaleDateString('ru-RU')}</option>)}
        </select></label>
        <label>Новая версия<select aria-label="Снимок после обновления" value={mergeUpdatedId ?? ''} onChange={event => setMergeUpdatedId(Number(event.target.value) || null)} disabled={mergeBusy}>
          {data.snapshots.map(snapshot => <option key={snapshot.id} value={snapshot.id}>{snapshot.label} · {new Date(snapshot.created_at).toLocaleDateString('ru-RU')}</option>)}
        </select></label>
      </div>
      <button onClick={() => void compareMerge()} disabled={mergeBusy || mergeBaseId === null || mergeUpdatedId === null || mergeBaseId === mergeUpdatedId}>Сравнить обновление</button>
      {mergeError && !mergeReport && <p role="alert">{mergeError}</p>}
    </section>}
    {!data && !error && <p className="history-note">Загрузка…</p>}
    {comparison && <SnapshotComparison comparison={comparison} close={() => { ++comparisonRequest.current; setComparison(null); }} />}
    {mergeReport && <MergeDialog report={mergeReport} choices={mergeChoices} setChoice={setMergeChoice} close={() => { setMergeReport(null); setMergeError(''); }} prepare={() => void prepareMerge()} busy={mergeBusy} error={mergeError} />}
    {preview && <ChangePreviewDialog preview={preview} busy={editorBusy} error={error} close={() => setPreview(null)} apply={() => void apply()} />}
  </section>;
}
