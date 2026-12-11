import { fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeAll, expect, test, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { ConfigSnapshots } from './ConfigSnapshots';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
beforeAll(() => { HTMLDialogElement.prototype.showModal = function () { this.setAttribute('open', ''); }; });
const config = { id: 1, app_id: 'pacman:git', path: '/test/Mon.qml' };
const snapshot = { id: 1, app_id: 'pacman:git', label: 'До правки', created_at: '2026-12-10T12:00:00Z', installed_version: '1', commit: null };

test('explicit file registration and snapshot creation lead to a current-file diff', async () => {
  const configs: typeof config[] = [];
  const snapshots: typeof snapshot[] = [];
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'recover_transactions') return { recovered: 0, conflicts: [] };
    if (command === 'list_profiles') return [];
    if (command === 'list_snapshot_files') return [];
    const input = args as Record<string, unknown>;
    if (command === 'list_configs') return [...configs];
    if (command === 'list_snapshots') return [...snapshots];
    if (command === 'register_config') { if (input.appId !== 'pacman:git' || input.path !== '/test/Mon.qml ') throw 'Wrong config'; configs.push(config); return 1; }
    if (command === 'create_snapshot') { if (input.appId !== 'pacman:git' || input.label !== 'До правки') throw 'Wrong snapshot'; snapshots.push(snapshot); return 1; }
    if (command === 'diff_snapshot' && input.snapshotId === 1) return [{ path: '/test/Mon.qml', status: 'modified', diff: '--- snapshot\n+++ current\n@@ -1 +1 @@\n-interval: 1000\n+interval: 1200\n', before_mode: 420, after_mode: 420, binary: false, message: null }];
    throw `Unexpected command ${command}`;
  });
  render(<ConfigSnapshots appId="pacman:git" />);
  const add = await screen.findByRole('button', { name: 'Добавить файл' });
  await userEvent.type(screen.getByRole('textbox', { name: 'Путь к конфигу' }), '/test/Mon.qml ');
  await userEvent.click(add);
  expect(await screen.findByText('/test/Mon.qml')).toBeInTheDocument();
  await userEvent.type(screen.getByRole('textbox', { name: 'Название снимка' }), 'До правки');
  await userEvent.click(screen.getByRole('button', { name: 'Создать снимок' }));
  await userEvent.click(await screen.findByRole('button', { name: 'Сравнить До правки' }));
  const dialog = await screen.findByRole('dialog', { name: 'Сравнение снимка' });
  expect(await within(dialog).findByText('-interval: 1000')).toBeInTheDocument();
  expect(within(dialog).getByText('+interval: 1200')).toBeInTheDocument();
  expect(within(dialog).getByText('Изменён')).toBeInTheDocument();
  await userEvent.click(within(dialog).getByRole('button', { name: 'Закрыть сравнение' }));
  expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
});

test('registration errors retain the chosen path and do not add a file', async () => {
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'recover_transactions') return { recovered: 0, conflicts: [] };
    if (command === 'register_config') throw 'Симлинк. Укажите путь к самому файлу';
    return [];
  });
  render(<ConfigSnapshots appId="pacman:git" />);
  await screen.findByRole('button', { name: 'Добавить файл' });
  const input = screen.getByRole('textbox', { name: 'Путь к конфигу' });
  await userEvent.type(input, '/test/link');
  await userEvent.click(screen.getByRole('button', { name: 'Добавить файл' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('Симлинк');
  expect(input).toHaveValue('/test/link');
  expect(screen.getByRole('button', { name: 'Создать снимок' })).toBeDisabled();
});

test('a snapshot response from the previous package does not appear after selection changes', async () => {
  let finish: (value: unknown) => void = () => {};
  vi.mocked(invoke).mockImplementation((command, args) => {
    if (command === 'recover_transactions') return Promise.resolve({ recovered: 0, conflicts: [] });
    if (command === 'list_configs') return Promise.resolve([config]);
    if (command === 'list_snapshots') return (args as { appId: string }).appId === 'pacman:git' ? new Promise(resolve => { finish = resolve; }) : Promise.resolve([]);
    return Promise.reject('Unexpected command');
  });
  const view = render(<ConfigSnapshots appId="pacman:git" />);
  view.rerender(<ConfigSnapshots appId="flatpak:other" />);
  finish([snapshot]);
  expect(await screen.findByText('Снимков пока нет')).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: 'Сравнить До правки' })).not.toBeInTheDocument();
});

test('registered config can be edited, previewed and applied after explicit confirmation', async () => {
  const preview = {
    id: 'tx-1',
    files: [{ path: '/test/settings.json', old_hash: 'a'.repeat(64), old_mode: 420, new_hash: 'b'.repeat(64), new_mode: 420, diff: '-{"enabled":false}\n+{"enabled":true}\n', binary: false }],
  };
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'recover_transactions') return { recovered: 0, conflicts: [] };
    const input = args as Record<string, unknown>;
    if (command === 'list_configs') return [config];
    if (command === 'list_snapshots') return [];
    if (command === 'read_config') return { id: 1, path: config.path, contents: '{"enabled":false}\n', mode: 420, hash: 'a'.repeat(64) };
    if (command === 'prepare_changes') {
      expect(input.edits).toEqual([{ config_id: 1, contents: '{"enabled":true}\n', expected_hash: 'a'.repeat(64), expected_mode: 420 }]);
      return preview;
    }
    if (command === 'apply_changes') {
      expect(input.previewId).toBe('tx-1');
      return { transaction_id: 'tx-1', applied: 1 };
    }
    throw `Unexpected command ${command}`;
  });
  render(<ConfigSnapshots appId="pacman:git" />);
  expect(await screen.findByRole('textbox', { name: 'Содержимое конфига' })).toHaveValue('{"enabled":false}\n');
  const editor = screen.getByRole('textbox', { name: 'Содержимое конфига' });
  await userEvent.clear(editor);
  fireEvent.change(editor, { target: { value: '{"enabled":true}\n' } });
  await userEvent.click(screen.getByRole('button', { name: 'Проверить изменения' }));
  const dialog = await screen.findByRole('dialog', { name: 'Проверка изменений' });
  expect(within(dialog).getByText('+{"enabled":true}')).toBeInTheDocument();
  await userEvent.click(within(dialog).getByRole('button', { name: 'Применить' }));
  expect(await screen.findByText('Изменения применены')).toBeInTheDocument();
});

test('editor keeps its content when preview is rejected', async () => {
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'recover_transactions') return { recovered: 0, conflicts: [] };
    if (command === 'list_configs') return [config];
    if (command === 'list_snapshots') return [];
    if (command === 'read_config') return { id: 1, path: config.path, contents: '{}\n', mode: 420, hash: 'a'.repeat(64) };
    if (command === 'prepare_changes') throw 'Неверный JSON';
    throw `Unexpected command ${command}`;
  });
  render(<ConfigSnapshots appId="pacman:git" />);
  const editor = await screen.findByRole('textbox', { name: 'Содержимое конфига' });
  await userEvent.clear(editor);
  fireEvent.change(editor, { target: { value: '{broken' } });
  await userEvent.click(screen.getByRole('button', { name: 'Проверить изменения' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('Неверный JSON');
  expect(editor).toHaveValue('{broken');
});

test('an unavailable diff cannot be confirmed and apply errors stay inside the dialog', async () => {
  let available = false;
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'recover_transactions') return { recovered: 0, conflicts: [] };
    if (command === 'list_configs') return [config];
    if (command === 'list_snapshots') return [];
    if (command === 'read_config') return { id: 1, path: config.path, contents: '{}\n', mode: 420, hash: 'a'.repeat(64) };
    if (command === 'prepare_changes') return { id: 'tx', files: [{ path: config.path, diff: available ? '-{}\n+{"a":1}' : null, binary: false, old_mode: 420, new_mode: 420 }] };
    if (command === 'apply_changes') throw 'Файл изменён вне менеджера';
    throw `Unexpected command ${command}`;
  });
  render(<ConfigSnapshots appId="pacman:git" />);
  fireEvent.change(await screen.findByRole('textbox', { name: 'Содержимое конфига' }), { target: { value: '{"a":1}' } });
  await userEvent.click(screen.getByRole('button', { name: 'Проверить изменения' }));
  let dialog = await screen.findByRole('dialog', { name: 'Проверка изменений' });
  expect(within(dialog).getByRole('button', { name: 'Применить' })).toBeDisabled();
  expect(within(dialog).getByText(/Просмотр изменений недоступен/)).toBeInTheDocument();
  await userEvent.click(within(dialog).getByRole('button', { name: 'Отмена' }));
  available = true;
  await userEvent.click(screen.getByRole('button', { name: 'Проверить изменения' }));
  dialog = await screen.findByRole('dialog', { name: 'Проверка изменений' });
  await userEvent.click(within(dialog).getByRole('button', { name: 'Применить' }));
  expect(await within(dialog).findByRole('alert')).toHaveTextContent('Файл изменён вне менеджера');
});

test('recovery conflicts are shown when configs are opened', async () => {
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'list_configs') return [config];
    if (command === 'list_snapshots') return [];
    if (command === 'recover_transactions') return { recovered: 0, conflicts: ['Требуется восстановление: /test/Mon.qml'] };
    if (command === 'read_config') return { id: 1, path: config.path, contents: '{}\n', mode: 420, hash: 'a'.repeat(64) };
    throw `Unexpected command ${command}`;
  });
  render(<ConfigSnapshots appId="pacman:git" />);
  expect(await screen.findByRole('alert')).toHaveTextContent('Требуется восстановление: /test/Mon.qml');
});

test('window focus performs a full rescan and reports external changes', async () => {
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'recover_transactions') return { recovered: 0, conflicts: [] };
    if (command === 'list_configs') return [config];
    if (command === 'list_snapshots') return [];
    if (command === 'read_config') return { id: 1, path: config.path, contents: '{}\n', mode: 420, hash: 'a'.repeat(64) };
    if (command === 'scan_config_changes') return [{ app_id: 'pacman:git', path: config.path, kind: 'modified', message: null }];
    throw `Unexpected command ${command}`;
  });
  render(<ConfigSnapshots appId="pacman:git" />);
  await screen.findByRole('textbox', { name: 'Содержимое конфига' });
  window.dispatchEvent(new Event('focus'));
  expect(await screen.findByRole('status')).toHaveTextContent('Внешние изменения: 1');
});

test('two snapshots show three-way conflict choices before a normal preview', async () => {
  const baseSnapshot = { ...snapshot, id: 1, label: 'База' };
  const updatedSnapshot = { ...snapshot, id: 2, label: 'Обновление' };
  const preview = {
    id: 'merge-tx',
    files: [{ path: config.path, old_hash: 'a'.repeat(64), old_mode: 420, new_hash: 'b'.repeat(64), new_mode: 420, diff: '-interval: 1200\n+interval: 800\n', binary: false }],
  };
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'recover_transactions') return { recovered: 0, conflicts: [] };
    if (command === 'list_profiles') return [];
    if (command === 'list_snapshot_files') return [];
    const input = args as Record<string, unknown>;
    if (command === 'list_configs') return [config];
    if (command === 'list_snapshots') return [updatedSnapshot, baseSnapshot];
    if (command === 'read_config') return { id: 1, path: config.path, contents: 'interval: 1200\n', mode: 420, hash: 'a'.repeat(64) };
    if (command === 'merge_config_snapshots') {
      expect(input.baseSnapshotId).toBe(1);
      expect(input.updatedSnapshotId).toBe(2);
      return {
        base_snapshot_id: 1,
        updated_snapshot_id: 2,
        files: [{
          path: config.path,
          status: 'conflict',
          message: 'Конфликтов: 1. Выберите вариант для каждого конфликта.',
          diff: null,
          binary: false,
          conflicts: [{ id: 0, base: 'interval: 1000\n', personal: 'interval: 1200\n', updated: 'interval: 800\n' }],
        }],
      };
    }
    if (command === 'prepare_merge_changes') {
      expect(input.resolutions).toEqual([{ path: config.path, choices: ['updated'] }]);
      return preview;
    }
    throw `Unexpected command ${command}`;
  });
  render(<ConfigSnapshots appId="pacman:git" />);
  await userEvent.click(await screen.findByRole('button', { name: 'Сравнить обновление' }));
  const dialog = await screen.findByRole('dialog', { name: 'Изменения после обновления' });
  expect(within(dialog).getByText('Текущий файл')).toBeInTheDocument();
  expect(within(dialog).getByText('interval: 1000')).toBeInTheDocument();
  expect(within(dialog).getByText('interval: 1200')).toBeInTheDocument();
  expect(within(dialog).getByText('interval: 800')).toBeInTheDocument();
  const prepare = within(dialog).getByRole('button', { name: 'Подготовить перенос' });
  expect(prepare).toBeDisabled();
  await userEvent.click(within(dialog).getByRole('radio', { name: 'Взять версию обновления' }));
  expect(prepare).not.toBeDisabled();
  await userEvent.click(prepare);
  const previewDialog = await screen.findByRole('dialog', { name: 'Проверка изменений' });
  expect(within(previewDialog).getByText('+interval: 800')).toBeInTheDocument();
});
