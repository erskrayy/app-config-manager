import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { AppRecord, InventoryReport, Source } from '../lib/contracts';
import { AppHistory } from '../features/history/AppHistory';
import { ConfigSnapshots } from '../features/history/ConfigSnapshots';
import { DarkShadowSettings } from '../features/history/DarkShadowSettings';
import './app.css';

const sourceNames: Record<Source, string> = { pacman: 'Pacman', flatpak: 'Flatpak', manual: 'Вручную' };
const versionNames = { package: 'Версия пакета', application: 'Версия приложения', commit: 'Версия по commit', unknown: 'Версия неизвестна' };

function Icon({ name, size = 18 }: { name: 'search' | 'refresh' | 'package' | 'arrow' | 'close'; size?: number }) {
  const paths: Record<typeof name, ReactNode> = {
    search: <><circle cx="10.5" cy="10.5" r="6.5" /><path d="m16 16 4 4" /></>,
    refresh: <><path d="M20 7v5h-5M4 17v-5h5" /><path d="M5.5 7a7.5 7.5 0 0 1 12-2L20 8M4 16l2.5 3a7.5 7.5 0 0 0 12-2" /></>,
    package: <><path d="m12 3 9 5v9l-9 5-9-5V8l9-5Z M3 8l9 5 9-5M12 13v9M7.5 5.5l9 5" /></>,
    arrow: <path d="m9 6 6 6-6 6" />,
    close: <path d="m6 6 12 12M18 6 6 18" />,
  };
  return <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">{paths[name]}</svg>;
}

function version(app: AppRecord) { return app.installed_version || app.commit?.slice(0, 12) || 'Не определена'; }

export function App() {
  const [report, setReport] = useState<InventoryReport>({ apps: [], source_errors: [] });
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState('');
  const [query, setQuery] = useState('');
  const [source, setSource] = useState<Source | 'all'>('all');
  const [selected, setSelected] = useState<string | null>(null);
  const [scannedAt, setScannedAt] = useState<Date | null>(null);
  const [description, setDescription] = useState<{ id: string; text: string | null; error?: string } | null>(null);

  async function scan() {
    setBusy(true);
    setError('');
    try {
      const next = await invoke<InventoryReport>('scan_inventory');
      setReport(next);
      setScannedAt(new Date());
    } catch (err) {
      setError(String(err));
    } finally { setBusy(false); }
  }

  useEffect(() => { void scan(); }, []);
  const filtered = useMemo(() => report.apps.filter(app =>
    (source === 'all' || app.source === source) &&
    `${app.name} ${app.application_id || ''}`.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())
  ), [report, source, query]);
  const current = filtered.find(app => app.id === selected) || filtered[0];

  useEffect(() => {
    if (!current) return;
    let active = true;
    const id = current.id;
    invoke<string | null>('describe_app', { appId: id }).then(
      text => { if (active) setDescription({ id, text }); },
      err => { if (active) setDescription({ id, text: null, error: String(err) }); },
    );
    return () => { active = false; };
  }, [current?.id, scannedAt]);

  return <main className="app">
    <header className="toolbar">
      <div className="identity"><Icon name="package" size={23} /><h1>Программы</h1><span className="total">{report.apps.length}</span></div>
      <label className="search"><Icon name="search" /><input type="search" aria-label="Поиск программ" placeholder="Найти пакет…" value={query} onChange={e => setQuery(e.target.value)} />{query && <button aria-label="Очистить поиск" onClick={() => setQuery('')}><Icon name="close" size={15} /></button>}</label>
      <button className={`scan ${busy ? 'busy' : ''}`} onClick={() => void scan()} disabled={busy} aria-label="Сканировать" title="Сканировать"><Icon name="refresh" /><span>{busy ? 'Сканирование' : 'Сканировать'}</span></button>
    </header>

    {(error || report.source_errors.length > 0) && <div className="errors" role="alert">{error && <p>{error}</p>}{report.source_errors.map((item, i) => <p key={`${item.source}-${i}`}><b>{item.source}</b> · {item.message}</p>)}</div>}

    <div className="content">
      <section className="catalog" aria-label="Каталог программ">
        <nav className="filters" aria-label="Источники программ">
          {(['all', 'pacman', 'flatpak'] as const).map(item => <button key={item} className={source === item ? 'active' : ''} aria-pressed={source === item} onClick={() => setSource(item)}>{item === 'all' ? 'Все' : sourceNames[item]}<span>{item === 'all' ? report.apps.length : report.apps.filter(app => app.source === item).length}</span></button>)}
        </nav>
        <div className="columns"><span>Пакет</span><span>Источник</span><span>Версия</span><span /></div>
        <div className="app-list" aria-busy={busy}>
          {filtered.map(app => <button className={`app-row ${app.id === current?.id ? 'selected' : ''}`} key={app.id} onClick={() => setSelected(app.id)} aria-pressed={app.id === current?.id}>
            <span className="package-name">{app.name}</span>
            <span className={`package-source ${app.source}`}><i />{sourceNames[app.source]}</span>
            <code>{version(app)}</code><Icon name="arrow" size={14} />
          </button>)}
          {filtered.length === 0 && <div className="empty">{busy ? 'Сканирование…' : 'Ничего не найдено'}</div>}
        </div>
        <footer className="list-footer"><span>{filtered.length} / {report.apps.length}</span><span>{scannedAt?.toLocaleTimeString('ru-RU', { hour: '2-digit', minute: '2-digit' })}</span></footer>
      </section>

      <section className="details" aria-label="Сведения о программе">
        {current ? <div className="detail-content" key={current.id}>
          <div className="detail-header"><div className="package-glyph"><Icon name="package" size={34} /></div><span className={`source-label ${current.source}`}>{sourceNames[current.source]}</span></div>
          <h2>{current.name}</h2>
          {current.application_id && <p className="application-id">{current.application_id}</p>}
          <div className="description" aria-live="polite">{description?.id === current.id ? description.error ? <p className="description-error">Описание недоступно<span>{description.error}</span></p> : <p>{description.text || 'Описание отсутствует'}</p> : <p className="loading-description">Загрузка описания…</p>}</div>

          <dl className="metadata">
            <div className="version-field"><dt>{versionNames[current.version_kind]}</dt><dd><code>{version(current)}</code></dd></div>
            {current.package_origin && <div><dt>Тип</dt><dd>{current.package_origin === 'foreign' ? 'Foreign' : 'Репозиторий'}</dd></div>}
            {current.scope && <div><dt>Установка</dt><dd>{current.scope}</dd></div>}
            {current.branch && <div><dt>Ветка</dt><dd>{current.branch}</dd></div>}
            {current.arch && <div><dt>Архитектура</dt><dd>{current.arch}</dd></div>}
            <div><dt>Обновления</dt><dd className="muted">Не проверяется</dd></div>
          </dl>
          {current.package_origin === 'foreign' && <p className="origin-note">Пакет вне репозиториев. Может быть установлен из AUR или вручную.</p>}
          {current.commit && <details className="technical"><summary>Commit</summary><code>{current.commit}</code></details>}
          <AppHistory appId={current.id} scannedAt={scannedAt} />
          {current.id === 'manual:darkshadow' && <DarkShadowSettings />}
          <ConfigSnapshots appId={current.id} />
        </div> : <div className="detail-placeholder">Выберите пакет</div>}
      </section>
    </div>
  </main>;
}
