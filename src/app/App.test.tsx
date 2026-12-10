import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, test, vi } from 'vitest';
import { App } from './App';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
import { invoke } from '@tauri-apps/api/core';

const apps = [
  { id: 'pacman:git', name: 'git', source: 'pacman', installed_version: '2.50-1', version_kind: 'package', package_origin: 'foreign', config_support: 'none', application_id: null, scope: null, branch: null, arch: null, commit: null },
  { id: 'flatpak:system:stable:x86_64:org.mozilla.firefox', name: 'Firefox', source: 'flatpak', installed_version: '158', version_kind: 'application', package_origin: null, config_support: 'none', application_id: 'org.mozilla.firefox', scope: 'system', branch: 'stable', arch: 'x86_64', commit: 'abcdef' },
];

test('search filters real inventory while source errors stay visible', async () => {
  vi.mocked(invoke).mockResolvedValue({ apps, source_errors: [{ source: 'flatpak:user', message: 'Источник недоступен' }] });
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
});

test('rescan failure retains the previously displayed inventory', async () => {
  vi.mocked(invoke).mockResolvedValueOnce({ apps, source_errors: [] }).mockRejectedValueOnce('IPC unavailable');
  render(<App />);
  await screen.findByRole('button', { name: /Firefox/ });
  await userEvent.click(screen.getByRole('button', { name: /Сканировать/ }));
  expect(await screen.findByRole('alert')).toHaveTextContent('IPC unavailable');
  expect(screen.getByRole('button', { name: /Firefox/ })).toBeInTheDocument();
});
