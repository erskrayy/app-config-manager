import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeAll, expect, test, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { DarkShadowSettings } from './DarkShadowSettings';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
beforeAll(() => { HTMLDialogElement.prototype.showModal = function () { this.setAttribute('open', ''); }; });
const contents = '{"main":"DP-1","bar_all":true,"future":{"value":42}}';
const settings = {
  detection: { version: '5.06', capabilities: { version: true, known_configs: true, schema_supported: true, json_forms: true, reload: false }, errors: [] },
  files: [
    { kind: 'screens', format: 'json', path: '/fixture/screens.json', exists: true, editable: true, contents, hash: 'baseline', mode: 416, error: null },
    { kind: 'bar', format: 'json', path: '/fixture/bar.json', exists: true, editable: true, contents: '{"enabled":true,"position":"top","height":32,"opacity":0.6,"autohide":false}', hash: 'bar-baseline', mode: 416, error: null },
    { kind: 'desktop', format: 'json', path: '/fixture/desktop.json', exists: true, editable: true, contents: '{"autoHide":true,"widgetBlur":true,"widgetTheme":"google","dock":{"enabled":true,"position":"bottom","opacity":0.86,"iconSize":34},"widgets":{"weather":{"enabled":false}}}', hash: 'desktop-baseline', mode: 416, error: null },
    { kind: 'mon_qml', format: 'qml', path: '/fixture/Mon.qml', exists: true, editable: false, contents: 'Singleton {}', hash: 'qml', mode: 420, error: null },
  ],
  schemas: [
    { kind: 'screens', fields: [
    { path: 'main', label: 'Главный монитор', kind: 'text', min: null, max: null, options: [] },
    { path: 'bar_all', label: 'Панель на всех экранах', kind: 'boolean', min: null, max: null, options: [] },
    ] },
    { kind: 'bar', fields: [
      { path: 'enabled', label: 'Панель включена', kind: 'boolean', min: null, max: null, options: [] },
      { path: 'position', label: 'Положение панели', kind: 'select', min: null, max: null, options: ['top', 'bottom', 'left', 'right'] },
      { path: 'height', label: 'Высота панели', kind: 'integer', min: 16, max: 128, options: [] },
      { path: 'opacity', label: 'Прозрачность панели', kind: 'number', min: 0, max: 1, options: [] },
      { path: 'autohide', label: 'Автоскрытие панели', kind: 'boolean', min: null, max: null, options: [] },
    ] },
    { kind: 'desktop', fields: [
      { path: 'autoHide', label: 'Автоскрытие', kind: 'boolean', min: null, max: null, options: [] },
      { path: 'widgetBlur', label: 'Размытие виджетов', kind: 'boolean', min: null, max: null, options: [] },
      { path: 'widgetTheme', label: 'Тема виджетов', kind: 'text', min: null, max: null, options: [] },
      { path: 'dock.enabled', label: 'Док включён', kind: 'boolean', min: null, max: null, options: [] },
      { path: 'dock.position', label: 'Положение дока', kind: 'select', min: null, max: null, options: ['bottom', 'top', 'left', 'right'] },
      { path: 'dock.opacity', label: 'Прозрачность дока', kind: 'number', min: 0, max: 1, options: [] },
      { path: 'dock.iconSize', label: 'Размер иконок дока', kind: 'integer', min: 16, max: 96, options: [] },
      { path: 'widgets.weather.enabled', label: 'Виджет weather', kind: 'boolean', min: null, max: null, options: [] },
    ] },
  ],
};

test('forms preserve unknown keys and require diff confirmation before apply', async () => {
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'darkshadow_settings') return settings;
    if (command === 'recover_transactions') return { recovered: 0, conflicts: [] };
    if (command === 'darkshadow_monitors') return ['DP-1', 'DP-2'];
    if (command === 'prepare_darkshadow_changes') return { id: 'preview', files: [{ path: '/fixture/screens.json', diff: '-DP-1\n+DP-2', binary: false }] };
    return {};
  });
  render(<DarkShadowSettings />);
  fireEvent.change(await screen.findByLabelText('Главный монитор'), { target: { value: 'DP-2' } });
  fireEvent.change(screen.getByLabelText('Высота панели'), { target: { value: '36' } });
  fireEvent.change(screen.getByLabelText('Положение дока'), { target: { value: 'top' } });
  fireEvent.click(screen.getByLabelText('Виджет weather'));
  expect(invoke).not.toHaveBeenCalledWith('apply_changes', expect.anything());
  fireEvent.click(screen.getByText('Проверить настройки'));
  const dialog = await screen.findByRole('dialog', { name: 'Проверка изменений' });
  const call = vi.mocked(invoke).mock.calls.find(([command]) => command === 'prepare_darkshadow_changes')!;
  const edits = (call[1] as { edits: { kind: string; contents: string; expected_hash: string; expected_mode: number }[] }).edits;
  const screensEdit = edits.find(edit => edit.kind === 'screens')!;
  expect(JSON.parse(screensEdit.contents)).toEqual({ main: 'DP-2', bar_all: true, future: { value: 42 } });
  expect(screensEdit.expected_hash).toBe('baseline');
  expect(screensEdit.expected_mode).toBe(416);
  expect(JSON.parse(edits.find(edit => edit.kind === 'bar')!.contents).height).toBe(36);
  expect(JSON.parse(edits.find(edit => edit.kind === 'desktop')!.contents).dock.position).toBe('top');
  expect(JSON.parse(edits.find(edit => edit.kind === 'desktop')!.contents).widgets.weather.enabled).toBe(true);
  expect(screen.queryByLabelText('Mon.qml')).not.toBeInTheDocument();
  fireEvent.click(within(dialog).getByText('Применить'));
  expect(await screen.findByRole('status')).toHaveTextContent('Изменения применены');
  expect(invoke).toHaveBeenCalledWith('apply_changes', { previewId: 'preview' });
});

test('invalid JSON is visible without editable fields and recovery conflicts remain visible', async () => {
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'darkshadow_settings') return { ...settings, files: [{ ...settings.files[0], contents: '{broken' }] };
    if (command === 'recover_transactions') return { recovered: 0, conflicts: ['Незавершённое восстановление'] };
    if (command === 'darkshadow_monitors') return ['DP-1'];
    return {};
  });
  render(<DarkShadowSettings />);
  expect(await screen.findByText(/Неверный JSON/)).toBeInTheDocument();
  expect(await screen.findByText('Незавершённое восстановление')).toBeInTheDocument();
  expect(screen.queryByLabelText('Главный монитор')).not.toBeInTheDocument();
  expect(screen.getByText('Проверить настройки')).toBeDisabled();
});

test('unknown DarkShadow schema remains text-only', async () => {
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'darkshadow_settings') return {
      ...settings,
      detection: { ...settings.detection, version: '5.07', capabilities: { ...settings.detection.capabilities, schema_supported: false, json_forms: false } },
    };
    if (command === 'recover_transactions') return { recovered: 0, conflicts: [] };
    if (command === 'darkshadow_monitors') return [];
    return {};
  });
  render(<DarkShadowSettings />);
  expect(await screen.findByText(/Версия схемы не поддерживается формами/)).toBeInTheDocument();
  expect(screen.queryByLabelText('Главный монитор')).not.toBeInTheDocument();
  expect(screen.getByText('Проверить настройки')).toBeDisabled();
});

test('incompatible known field types keep the whole file text-only', async () => {
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'darkshadow_settings') return {
      ...settings,
      files: [{ ...settings.files[0], contents: '{"main":"DP-1","bar_all":null}' }, ...settings.files.slice(1)],
    };
    if (command === 'recover_transactions') return { recovered: 0, conflicts: [] };
    if (command === 'darkshadow_monitors') return [];
    return {};
  });
  render(<DarkShadowSettings />);
  expect(await screen.findByText(/Схема файла не поддерживается формой/)).toBeInTheDocument();
  expect(screen.queryByLabelText('Главный монитор')).not.toBeInTheDocument();
  expect(screen.getByText('Проверить настройки')).toBeDisabled();
});

test('shell restart asks for confirmation and never runs on cancel', async () => {
  const calls: string[] = [];
  vi.mocked(invoke).mockImplementation(async command => {
    calls.push(command);
    if (command === 'darkshadow_settings') return settings;
    if (command === 'recover_transactions') return { recovered: 0, conflicts: [] };
    if (command === 'darkshadow_monitors') return [];
    if (command === 'restart_darkshadow_shell') return 'Оболочка перезапущена';
    return {};
  });
  render(<DarkShadowSettings />);
  await screen.findByText('Версия:');
  await fireEvent.click(screen.getByRole('button', { name: 'Перезапустить оболочку' }));
  expect(screen.getByRole('alert')).toHaveTextContent('Меню и панели закроются');
  await fireEvent.click(screen.getByRole('button', { name: 'Отмена' }));
  expect(calls).not.toContain('restart_darkshadow_shell');

  await fireEvent.click(screen.getByRole('button', { name: 'Перезапустить оболочку' }));
  await fireEvent.click(screen.getByRole('button', { name: 'Да, перезапустить' }));
  expect(await screen.findByRole('status')).toHaveTextContent('Оболочка перезапущена');
  expect(calls).toContain('restart_darkshadow_shell');
});
