import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { ConfigRecord, FileDiff, SnapshotRecord } from '../../lib/contracts';

const statuses: Record<string, string> = { unchanged: 'Без изменений', modified: 'Изменён', added: 'Добавлен', removed: 'Удалён', permissions: 'Изменены права', symlink: 'Симлинк', unreadable: 'Не прочитан' };
const mode = (value: number | null) => value === null ? 'нет' : value.toString(8).padStart(3, '0');
type Comparison = { snapshot: SnapshotRecord; files: FileDiff[] | null; error?: string };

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
  const scope = useRef(0);
  const comparisonRequest = useRef(0);

  async function load(epoch: number) {
    const [configs, snapshots] = await Promise.all([
      invoke<ConfigRecord[]>('list_configs', { appId }),
      invoke<SnapshotRecord[]>('list_snapshots', { appId }),
    ]);
    if (scope.current === epoch) setData({ configs, snapshots });
  }
  useEffect(() => {
    const epoch = ++scope.current;
    setData(null); setError(''); setPath(''); setLabel(''); setBusy(false); setComparison(null);
    void load(epoch).catch(err => { if (scope.current === epoch) setError(String(err)); });
    return () => { ++scope.current; ++comparisonRequest.current; };
  }, [appId]);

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

  return <section className="config-snapshots" aria-label="Файлы и снимки">
    <h3>Файлы и снимки</h3>
    {error && <p className="snapshot-error" role="alert">{error}</p>}
    <form onSubmit={event => { event.preventDefault(); void mutate('register_config'); }}>
      <input aria-label="Путь к конфигу" placeholder="Абсолютный путь к файлу" value={path} onChange={event => setPath(event.target.value)} disabled={busy || !data} />
      <button disabled={busy || !data || !path.trim()}>Добавить файл</button>
    </form>
    {data?.configs.length ? <ul className="config-paths">{data.configs.map(config => <li key={config.id}><code title={config.path}>{config.path}</code></li>)}</ul> : <p className="history-note">Добавьте файлы для снимков</p>}
    <form onSubmit={event => { event.preventDefault(); void mutate('create_snapshot'); }}>
      <input aria-label="Название снимка" placeholder="Название снимка" maxLength={120} value={label} onChange={event => setLabel(event.target.value)} disabled={busy || !data?.configs.length} />
      <button aria-label="Создать снимок" disabled={busy || !data?.configs.length || !label.trim()}>Сохранить снимок</button>
    </form>
    <ul className="snapshot-list">{data?.snapshots.map(snapshot => <li key={snapshot.id}><button aria-label={`Сравнить ${snapshot.label}`} onClick={() => void compare(snapshot)}><span>{snapshot.label}</span><time dateTime={snapshot.created_at}>{new Date(snapshot.created_at).toLocaleDateString('ru-RU')}</time></button></li>)}</ul>
    {data && data.snapshots.length === 0 && <p className="history-note">Снимков пока нет</p>}
    {!data && !error && <p className="history-note">Загрузка…</p>}
    {comparison && <SnapshotComparison comparison={comparison} close={() => { ++comparisonRequest.current; setComparison(null); }} />}
  </section>;
}
