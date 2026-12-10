import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { HistoryEvent } from '../../lib/contracts';

const labels: Record<string, string> = {
  first_seen: 'Первое обнаружение',
  version_changed: 'Изменение версии',
  removed: 'Больше не обнаружен',
  reappeared: 'Снова обнаружен',
};

export function AppHistory({ appId, scannedAt }: { appId: string; scannedAt: Date | null }) {
  const [history, setHistory] = useState<{ id: string; events: HistoryEvent[]; error?: string } | null>(null);
  useEffect(() => {
    let active = true;
    setHistory(null);
    invoke<HistoryEvent[]>('list_app_history', { appId }).then(
      events => { if (active) setHistory({ id: appId, events }); },
      error => { if (active) setHistory({ id: appId, events: [], error: String(error) }); },
    );
    return () => { active = false; };
  }, [appId, scannedAt]);

  return <section className="history" aria-label="История версий">
    <h3>История версий</h3>
    <p className="history-note">Даты обнаружения менеджером</p>
    {history?.id !== appId ? <p className="history-note">Загрузка…</p> : history.error ? <p role="alert">{history.error}</p> : history.events.length === 0 ? <p className="history-note">Нет записей</p> : <ol>
      {history.events.map((event, index) => <li key={`${event.detected_at}-${index}`}>
        <div className="event-heading"><span>{labels[event.kind] || event.kind}</span><time dateTime={event.detected_at} title={new Date(event.detected_at).toLocaleString('ru-RU')}>{new Date(event.detected_at).toLocaleDateString('ru-RU')}</time></div>
        <div className="event-versions">{event.previous_version && <del>{event.previous_version}</del>}{event.installed_version && <code>{event.installed_version}</code>}</div>
        {(event.commit || event.previous_commit) && <div className="event-commits" aria-label="Ревизии">{event.previous_commit && <del title={event.previous_commit}>{event.previous_commit.slice(0, 12)}</del>}{event.commit && <code title={event.commit}>{event.commit.slice(0, 12)}</code>}</div>}
      </li>)}
    </ol>}
  </section>;
}
