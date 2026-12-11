import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, test, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { Profiles } from './Profiles';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

const snapshot = { id: 3, app_id: 'pacman:git', label: 'Рабочий вид', created_at: '2026-12-10T12:00:00Z', installed_version: '1', commit: null };
const profile = { id: 7, app_id: 'pacman:git', name: 'Рабочий', snapshot_id: 3, created_at: '2026-12-11T12:00:00Z', file_count: 2 };
const preview = { id: 'profile-tx', files: [{ path: '/test/Mon.qml', old_hash: 'a'.repeat(64), old_mode: 420, new_hash: 'b'.repeat(64), new_mode: 420, diff: '-interval: 1200\n+interval: 1000\n', binary: false }] };

test('profile creation uses the selected snapshot files and apply opens a preview', async () => {
  let created = false;
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    const input = args as Record<string, unknown>;
    if (command === 'list_profiles') return created ? [profile] : [];
    if (command === 'list_snapshot_files') return [
      { path: '/test/Mon.qml', object_hash: 'a'.repeat(64), mode: 420 },
      { path: '/test/screens.json', object_hash: 'b'.repeat(64), mode: 420 },
    ];
    if (command === 'create_profile') {
      expect(input.appId).toBe('pacman:git');
      expect(input.snapshotId).toBe(3);
      expect(input.name).toBe('Рабочий');
      expect(input.paths).toEqual(['/test/Mon.qml']);
      created = true;
      return 7;
    }
    if (command === 'preview_profile') {
      expect(input.profileId).toBe(7);
      return preview;
    }
    throw `Unexpected command ${command}`;
  });
  const onPreview = vi.fn();
  render(<Profiles appId="pacman:git" snapshots={[snapshot]} onPreview={onPreview} />);
  await screen.findByRole('checkbox', { name: 'Файл профиля /test/Mon.qml' });
  await userEvent.type(screen.getByRole('textbox', { name: 'Название профиля' }), 'Рабочий');
  await userEvent.click(screen.getByRole('checkbox', { name: 'Файл профиля /test/screens.json' }));
  await userEvent.click(screen.getByRole('button', { name: 'Создать профиль' }));
  await userEvent.click(await screen.findByRole('button', { name: 'Применить профиль Рабочий' }));
  await waitFor(() => expect(onPreview).toHaveBeenCalledWith(preview));
});

test('profile can be renamed inline', async () => {
  let current = [profile];
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'list_profiles') return current;
    if (command === 'list_snapshot_files') return [];
    if (command === 'rename_profile') {
      expect(args).toEqual({ profileId: 7, name: 'Эксперимент' });
      current = [{ ...profile, name: 'Эксперимент' }];
      return null;
    }
    throw `Unexpected command ${command}`;
  });
  render(<Profiles appId="pacman:git" snapshots={[snapshot]} onPreview={() => {}} />);
  await userEvent.click(await screen.findByRole('button', { name: 'Переименовать профиль Рабочий' }));
  const input = screen.getByRole('textbox', { name: 'Новое имя профиля Рабочий' });
  await userEvent.clear(input);
  await userEvent.type(input, 'Эксперимент');
  await userEvent.click(screen.getByRole('button', { name: 'Сохранить' }));
  expect(await screen.findByText('Эксперимент')).toBeInTheDocument();
});

test('profile errors stay visible and do not open a preview', async () => {
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'list_profiles') return [profile];
    if (command === 'list_snapshot_files') return [];
    if (command === 'preview_profile') throw 'Симлинк: /test/Mon.qml. Запись запрещена';
    throw `Unexpected command ${command}`;
  });
  const onPreview = vi.fn();
  render(<Profiles appId="pacman:git" snapshots={[snapshot]} onPreview={onPreview} />);
  await userEvent.click(await screen.findByRole('button', { name: 'Применить профиль Рабочий' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('Симлинк');
  expect(onPreview).not.toHaveBeenCalled();
});
