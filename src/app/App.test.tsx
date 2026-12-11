import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, test, vi } from 'vitest';
import { App } from './App';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
import { invoke } from '@tauri-apps/api/core';

const apps = [
  { id: 'pacman:git', name: 'git', source: 'pacman', installed_version: '2.50-1', version_kind: 'package', package_origin: 'foreign', config_support: 'none', application_id: null, scope: null, branch: null, arch: null, commit: null },
  { id: 'flatpak:system:stable:x86_64:org.mozilla.firefox', name: 'Firefox', source: 'flatpak', installed_version: '158', version_kind: 'application', package_origin: null, config_support: 'none', application_id: 'org.mozilla.firefox', scope: 'system', branch: 'stable', arch: 'x86_64', commit: 'abcdef' },
];

test('search filters real inventory while source errors stay visible', async () => {
  vi.mocked(invoke).mockImplementation(async command => command.startsWith('list_') ? [] : command === 'describe_app' ? 'Distributed version control system' : { apps, source_errors: [{ source: 'flatpak:user', message: 'Источник недоступен' }] });
  render(<App />);
  expect(await screen.findByRole('button', { name: /Firefox/ })).toBeInTheDocument();
  await userEvent.type(screen.getByRole('searchbox'), 'gIT');
  expect(screen.queryByRole('button', { name: /Firefox/ })).not.toBeInTheDocument();
  expect(screen.getByRole('button', { name: /git/ })).toBeInTheDocument();
  expect(screen.getByRole('alert')).toHaveTextContent('Источник недоступен');
  await userEvent.click(screen.getByRole('button', { name: /git/ }));
  const details = screen.getByRole('region', { name: 'Сведения о программе' });
  expect(within(details).getByText('2.50-1')).toBeInTheDocument();
  expect(within(details).getByText(/Foreign/, { selector: 'dd' })).toBeInTheDocument();
  expect(within(details).getByText('Не проверяется')).toBeInTheDocument();
  expect(await within(details).findByText('Distributed version control system')).toBeInTheDocument();
});

test('rescan failure retains the previously displayed inventory', async () => {
  let scans = 0;
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'describe_app') return null;
    if (command.startsWith('list_')) return [];
    if (scans++ === 0) return { apps, source_errors: [] };
    throw 'IPC unavailable';
  });
  render(<App />);
  await screen.findByRole('button', { name: /Firefox/ });
  await userEvent.click(screen.getByRole('button', { name: /Сканировать/ }));
  expect(await screen.findByRole('alert')).toHaveTextContent('IPC unavailable');
  expect(screen.getByRole('button', { name: /Firefox/ })).toBeInTheDocument();
});

test('an old description response cannot overwrite the selected package', async () => {
  let finishGit!: (value: string) => void;
  vi.mocked(invoke).mockImplementation((command, args) => {
    if (command === 'scan_inventory') return Promise.resolve({ apps, source_errors: [] });
    if (command.startsWith('list_')) return Promise.resolve([]);
    if ((args as { appId: string }).appId === 'pacman:git') return new Promise<string>(resolve => { finishGit = resolve; });
    return Promise.resolve('Web browser');
  });
  render(<App />);
  await userEvent.click(await screen.findByRole('button', { name: /Firefox/ }));
  expect(await screen.findByText('Web browser')).toBeInTheDocument();
  finishGit('Version control');
  expect(screen.queryByText('Version control')).not.toBeInTheDocument();
  expect(screen.getByText('Web browser')).toBeInTheDocument();
});

test('selected package shows observed version history and retains its description', async () => {
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'scan_inventory') return { apps, source_errors: [] };
    if (command === 'describe_app') return 'Distributed version control system';
    if (command === 'list_configs' || command === 'list_snapshots') return [];
    return [
      { app_id: 'pacman:git', kind: 'version_changed', detected_at: '2026-12-10T12:00:00.000Z', installed_version: '2.50-1', previous_version: '2.49-1', commit: null, previous_commit: null },
      { app_id: 'pacman:git', kind: 'first_seen', detected_at: '2026-12-09T12:00:00.000Z', installed_version: '2.49-1', previous_version: null, commit: null, previous_commit: null },
    ];
  });
  render(<App />);
  const history = await screen.findByRole('region', { name: 'История версий' });
  expect(await within(history).findByText('Изменение версии')).toBeInTheDocument();
  expect(within(history).getByText('Первое обнаружение')).toBeInTheDocument();
  expect(within(history).getAllByText('2.49-1').length).toBeGreaterThan(0);
  expect(within(history).getByText('2.50-1')).toBeInTheDocument();
  expect(await screen.findByText('Distributed version control system')).toBeInTheDocument();
});

test('history refreshes after scan and ignores a response for an old selection', async () => {
  let finishGit!: (value: unknown) => void;
  let firefoxHistory = 0;
  vi.mocked(invoke).mockImplementation((command, args) => {
    if (command === 'scan_inventory') return Promise.resolve({ apps, source_errors: [] });
    if (command === 'describe_app') return Promise.resolve('Package description');
    if (command === 'list_configs' || command === 'list_snapshots') return Promise.resolve([]);
    if ((args as { appId: string }).appId === 'pacman:git') return new Promise(resolve => { finishGit = resolve; });
    return Promise.resolve([{ app_id: apps[1].id, kind: firefoxHistory++ === 0 ? 'first_seen' : 'version_changed', detected_at: '2026-12-10T12:00:00Z', installed_version: '158', previous_version: '157', commit: 'b'.repeat(64), previous_commit: 'a'.repeat(64) }]);
  });
  render(<App />);
  await userEvent.click(await screen.findByRole('button', { name: /Firefox/ }));
  expect(await screen.findByText('Первое обнаружение')).toBeInTheDocument();
  finishGit([{ app_id: 'pacman:git', kind: 'removed', detected_at: '2026-12-10T12:00:00Z', installed_version: null, previous_version: '2', commit: null, previous_commit: null }]);
  expect(screen.queryByText('Больше не обнаружен')).not.toBeInTheDocument();
  await userEvent.click(screen.getByRole('button', { name: /Сканировать/ }));
  expect(await screen.findByText('Изменение версии')).toBeInTheDocument();
  expect(screen.getByText('bbbbbbbbbbbb')).toBeInTheDocument();
});
