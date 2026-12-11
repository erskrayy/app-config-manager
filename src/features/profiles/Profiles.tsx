import { useEffect, useState, type FormEvent } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { ChangePreview, ProfileRecord, SnapshotFile, SnapshotRecord } from '../../lib/contracts';

export function Profiles({ appId, snapshots, onPreview }: { appId: string; snapshots: SnapshotRecord[]; onPreview: (preview: ChangePreview) => void }) {
  const [profiles, setProfiles] = useState<ProfileRecord[] | null>(null);
  const [error, setError] = useState('');
  const [name, setName] = useState('');
  const [snapshotId, setSnapshotId] = useState<number | null>(null);
  const [files, setFiles] = useState<SnapshotFile[] | null>(null);
  const [selected, setSelected] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [renamingId, setRenamingId] = useState<number | null>(null);
  const [renameName, setRenameName] = useState('');

  useEffect(() => {
    let active = true;
    setProfiles(null); setError('');
    invoke<ProfileRecord[]>('list_profiles', { appId }).then(
      records => { if (active) setProfiles(records); },
      err => { if (active) { setProfiles([]); setError(String(err)); } },
    );
    return () => { active = false; };
  }, [appId]);

  useEffect(() => {
    setSnapshotId(current => current !== null && snapshots.some(snapshot => snapshot.id === current) ? current : snapshots[0]?.id ?? null);
  }, [snapshots]);

  useEffect(() => {
    if (snapshotId === null) { setFiles(null); setSelected([]); return; }
    let active = true;
    setFiles(null); setSelected([]);
    invoke<SnapshotFile[]>('list_snapshot_files', { snapshotId }).then(
      entries => {
        if (!active) return;
        setFiles(entries);
        setSelected(entries.map(entry => entry.path));
      },
      err => { if (active) setError(String(err)); },
    );
    return () => { active = false; };
  }, [snapshotId]);

  async function reload() {
    setProfiles(await invoke<ProfileRecord[]>('list_profiles', { appId }));
  }

  async function create(event: FormEvent) {
    event.preventDefault();
    if (snapshotId === null || !name.trim()) return;
    setBusy(true); setError('');
    try {
      await invoke('create_profile', { appId, snapshotId, name: name.trim(), paths: selected });
      setName('');
      await reload();
    } catch (err) { setError(String(err)); }
    finally { setBusy(false); }
  }

  async function rename(profile: ProfileRecord) {
    if (!renameName.trim()) return;
    setBusy(true); setError('');
    try {
      await invoke('rename_profile', { profileId: profile.id, name: renameName.trim() });
      setRenamingId(null);
      await reload();
    } catch (err) { setError(String(err)); }
    finally { setBusy(false); }
  }

  async function apply(profile: ProfileRecord) {
    setBusy(true); setError('');
    try {
      const preview = await invoke<ChangePreview>('preview_profile', { profileId: profile.id });
      onPreview(preview);
    } catch (err) { setError(String(err)); }
    finally { setBusy(false); }
  }

  function toggle(path: string) {
    setSelected(current => current.includes(path) ? current.filter(item => item !== path) : [...current, path]);
  }

  return <section className="profiles" aria-label="Профили настроек">
    <h4>Профили</h4>
    <p className="history-note">Именованный набор файлов из снимка. Применение идёт через проверку diff и не затрагивает файлы вне профиля.</p>
    {error && <p role="alert">{error}</p>}
    {snapshots.length === 0 ? <p className="history-note">Сначала создайте снимок.</p> : <form className="profile-create" onSubmit={event => void create(event)}>
      <label>Название профиля<input aria-label="Название профиля" maxLength={120} value={name} onChange={event => setName(event.target.value)} disabled={busy} placeholder="Например, рабочий вид" /></label>
      <label>Снимок<select aria-label="Снимок для профиля" value={snapshotId ?? ''} onChange={event => setSnapshotId(Number(event.target.value) || null)} disabled={busy}>
        {snapshots.map(snapshot => <option key={snapshot.id} value={snapshot.id}>{snapshot.label} · {new Date(snapshot.created_at).toLocaleDateString('ru-RU')}</option>)}
      </select></label>
      {files === null ? <p className="history-note">Чтение файлов снимка…</p> : <fieldset className="profile-files"><legend>Файлы профиля</legend>
        {files.map(file => <label key={file.path}><input type="checkbox" aria-label={`Файл профиля ${file.path}`} checked={selected.includes(file.path)} onChange={() => toggle(file.path)} disabled={busy} /><code>{file.path}</code></label>)}
      </fieldset>}
      <button disabled={busy || !name.trim() || snapshotId === null || selected.length === 0}>Создать профиль</button>
    </form>}
    {profiles === null ? <p className="history-note">Загрузка профилей…</p> : profiles.length === 0 ? <p className="history-note">Профилей пока нет.</p> : <ul className="profile-list">
      {profiles.map(profile => <li key={profile.id}>
        {renamingId === profile.id ? <form onSubmit={event => { event.preventDefault(); void rename(profile); }}>
          <input aria-label={`Новое имя профиля ${profile.name}`} value={renameName} maxLength={120} onChange={event => setRenameName(event.target.value)} disabled={busy} autoFocus />
          <button disabled={busy || !renameName.trim()}>Сохранить</button>
          <button type="button" onClick={() => setRenamingId(null)} disabled={busy}>Отмена</button>
        </form> : <div className="profile-row">
          <div><span>{profile.name}</span><small>{profile.file_count} файл(ов)</small></div>
          <div><button aria-label={`Применить профиль ${profile.name}`} onClick={() => void apply(profile)} disabled={busy}>Применить</button><button aria-label={`Переименовать профиль ${profile.name}`} onClick={() => { setRenamingId(profile.id); setRenameName(profile.name); }} disabled={busy}>Переименовать</button></div>
        </div>}
      </li>)}
    </ul>}
  </section>;
}
