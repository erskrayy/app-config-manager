import { useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { AppRecord, InventoryReport, Source } from '../lib/contracts';
import './app.css';

const sourceNames: Record<Source, string> = { pacman: 'Pacman', flatpak: 'Flatpak', manual: 'Вручную' };
const versionNames = { package: 'Версия пакета', application: 'Версия приложения', commit: 'Версия по commit', unknown: 'Версия неизвестна' };

function version(app: AppRecord) { return app.installed_version || app.commit?.slice(0, 12) || 'Не определена'; }

export function App() {
  const [report, setReport] = useState<InventoryReport>({ apps: [], source_errors: [] });
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState('');
  const [query, setQuery] = useState('');
  const [source, setSource] = useState<Source | 'all'>('all');
  const [selected, setSelected] = useState<string | null>(null);
  const [scannedAt, setScannedAt] = useState<Date | null>(null);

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

  return <div className="shell">
    <aside className="sidebar">
      <div className="brand"><span className="brand-icon" aria-hidden="true">▦</span><div>Менеджер<span>программ и настроек</span></div></div>
      <div className="section-label">РАБОЧЕЕ ПРОСТРАНСТВО</div>
      <div className="nav-active"><span aria-hidden="true">▤</span> Каталог программ <b>{report.apps.length}</b></div>
      <p className="sidebar-note">Версии и источники установленных программ на этом компьютере.</p>
      <div className="section-label sources-label">ИСТОЧНИКИ</div>
      <nav aria-label="Источники программ">
        {(['all', 'pacman', 'flatpak', 'manual'] as const).map(item => <button key={item} className={`source-button ${source === item ? 'chosen' : ''}`} aria-pressed={source === item} onClick={() => setSource(item)}>
          <span>{item === 'all' ? 'Все программы' : sourceNames[item]}</span>
          <span className="count">{item === 'all' ? report.apps.length : report.apps.filter(app => app.source === item).length}</span>
        </button>)}
      </nav>
      <div className="local-note"><span className="status-dot" /> Локальное приложение<small>Без аккаунта и облака</small></div>
    </aside>

    <main>
      <header className="topbar"><span>Этот компьютер <span className="separator">/</span> Каталог</span><span className="platform">Linux</span></header>
      <div className="workspace">
        <div className="heading-row"><div><div className="eyebrow">ОБЗОР СИСТЕМЫ</div><h1>Ваши программы</h1><p className="subtitle">Установленные версии — в одном месте.</p></div>
          <button className="scan-button" onClick={() => void scan()} disabled={busy}><span aria-hidden="true" className={busy ? 'spin' : ''}>↻</span> {busy ? 'Сканирование…' : 'Сканировать'}</button>
        </div>

        <div className="summary-strip"><div><span className="status-dot" /><b>{report.apps.length}</b> обнаружено</div><div>{scannedAt ? `Последнее сканирование: ${scannedAt.toLocaleTimeString('ru-RU', { hour: '2-digit', minute: '2-digit' })}` : 'Ожидание первого сканирования'}</div><div className="scan-scope">Только локальные данные</div></div>

        {(error || report.source_errors.length > 0) && <div className="errors" role="alert"><strong>Каталог получен не полностью</strong>{error && <p>{error}</p>}{report.source_errors.map((item, i) => <p key={`${item.source}-${i}`}><b>{item.source}:</b> {item.message}</p>)}<small>Программы из доступных источников остаются в списке.</small></div>}

        <div className="catalog-layout">
          <section className="catalog" aria-label="Каталог программ">
            <div className="search-wrap"><span aria-hidden="true">⌕</span><input type="search" aria-label="Поиск программ" placeholder="Поиск по названию или ID…" value={query} onChange={e => setQuery(e.target.value)} /><span className="search-count">{filtered.length}</span></div>
            <div className="table-heading"><span>ПРОГРАММА</span><span>УСТАНОВЛЕННАЯ ВЕРСИЯ</span></div>
            <div className="app-list" aria-busy={busy}>
              {filtered.map(app => <button className={`app-row ${app.id === current?.id ? 'selected' : ''}`} key={app.id} onClick={() => setSelected(app.id)} aria-pressed={app.id === current?.id}>
                <span className={`app-icon ${app.source}`} aria-hidden="true">{app.name.slice(0, 2).toUpperCase()}</span>
                <span className="app-name"><strong>{app.name}</strong><small>{sourceNames[app.source]}{app.scope ? ` · ${app.scope}` : ''}{app.branch ? ` · ${app.branch}` : ''}</small></span>
                <code>{version(app)}</code><span className="row-arrow" aria-hidden="true">›</span>
              </button>)}
              {filtered.length === 0 && <div className="empty"><span aria-hidden="true">▤</span><h2>{busy ? 'Читаем локальный каталог' : query || source !== 'all' ? 'Ничего не найдено' : 'Программы не обнаружены'}</h2><p>{busy ? 'Проверяем доступные источники…' : source === 'manual' ? 'Ручное добавление появится на следующем этапе.' : 'Измените поиск или проверьте доступность источников.'}</p></div>}
            </div>
            <footer className="list-footer">Показано {filtered.length} из {report.apps.length}<span>Pacman включает системные библиотеки</span></footer>
          </section>
          <section className="details" aria-label="Сведения о программе">
            {current ? <>
              <div className="detail-top"><span className={`app-icon large ${current.source}`} aria-hidden="true">{current.name.slice(0, 2).toUpperCase()}</span><span className="source-badge">{sourceNames[current.source]}</span></div>
              <h2>{current.name}</h2>{current.application_id && <p className="application-id">{current.application_id}</p>}
              <div className="detail-version"><span>{versionNames[current.version_kind]}</span><code>{version(current)}</code></div>
              <dl>
                <dt>Источник установки</dt><dd>{sourceNames[current.source]}</dd>
                {current.package_origin && <><dt>Тип пакета</dt><dd>{current.package_origin === 'foreign' ? 'Foreign (вне репозиториев)' : 'Репозитории'}</dd></>}
                {current.source === 'pacman' && !current.package_origin && <><dt>Тип пакета</dt><dd>Не определён</dd></>}
                {current.scope && <><dt>Область установки</dt><dd>{current.scope}</dd></>}
                {current.branch && <><dt>Ветка</dt><dd>{current.branch}</dd></>}
                {current.arch && <><dt>Архитектура</dt><dd>{current.arch}</dd></>}
                {current.commit && <><dt>Commit</dt><dd className="commit">{current.commit}</dd></>}
                <dt>Доступная версия</dt><dd>Не проверяется</dd>
                <dt>Настройки</dt><dd>Адаптер не подключён</dd>
              </dl>
              <div className="detail-note"><span aria-hidden="true">ⓘ</span><p>Это установленная версия. Проверка обновлений и редактирование настроек появятся в следующих этапах.</p></div>
              {current.package_origin === 'foreign' && <p className="foreign-note">Foreign может быть пакетом из AUR или установленным вручную.</p>}
            </> : <div className="detail-placeholder">Выберите программу, чтобы увидеть сведения о версии и источнике.</div>}
          </section>
        </div>
        <p className="workspace-footnote">Сканирование читает список установленных программ и не изменяет их настройки.</p>
      </div>
    </main>
  </div>;
}
