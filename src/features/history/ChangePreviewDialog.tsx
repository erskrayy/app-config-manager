import { useEffect, useRef } from 'react';
import type { ChangePreview } from '../../lib/contracts';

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
