import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeAll, expect, test, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { ConfigSnapshots } from './ConfigSnapshots';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
beforeAll(() => { HTMLDialogElement.prototype.showModal = function () { this.setAttribute('open', ''); }; });
const config = { id: 1, app_id: 'pacman:git', path: '/test/Mon.qml' };
const snapshot = { id: 1, app_id: 'pacman:git', label: 'До правки', created_at: '2026-12-10T12:00:00Z', installed_version: '1', commit: null };

test('explicit file registration and snapshot creation lead to a current-file diff', async () => {
  const configs: typeof config[] = [];
  const snapshots: typeof snapshot[] = [];
  vi.mocked(invoke).mockImplementation(async (command, args) => {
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
