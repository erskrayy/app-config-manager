# Менеджер программ и настроек

Локальное настольное приложение для Linux. Реализован первый этап: каталог установленных пакетов Pacman и приложений Flatpak, поиск, фильтры источников и сведения о версии. Русский интерфейс; сканирование ничего не устанавливает и не изменяет конфиги.

Описание выбранного пакета читается локально через `pacman -Qi` или `flatpak info`. Язык описания задаёт источник пакета. При переключении пакета запоздавший ответ не заменяет описание текущего выбора.

## Запуск

Нужны Node/npm, Rust/Cargo, GTK 3 и WebKitGTK 4.1. На машине разработки проверены Node 26, Rust 1.99, GTK 3.24 и WebKitGTK 2.54. Отсутствующий pacman или flatpak отображается как ошибка отдельного источника.

```sh
cd ~/Projects/app-config-manager
npm ci
npm run tauri -- dev
```

Сборка отдельного исполняемого файла без установочного пакета:

```sh
npm run tauri -- build --debug --no-bundle
./src-tauri/target/debug/app-config-manager
```

## Проверки

```sh
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
```

Быстрые тесты ядра без сборки WebKitGTK:

```sh
cargo test --manifest-path src-tauri/Cargo.toml --no-default-features
```

Реальное локальное сканирование в JSON:

```sh
cargo run --manifest-path src-tauri/Cargo.toml --no-default-features --example inventory
```

Типы API генерируются из Rust-моделей: `npm run contracts`. После изменений контрактов нужно обновить `src/lib/contracts.ts` и проверить сборку TypeScript.

## Как читается каталог

- Pacman: `pacman -Q` и `pacman -Qm`. Версия пакета сохраняется целиком, включая epoch и revision. Foreign означает отсутствие пакета в текущих репозиториях, а не доказанное происхождение из AUR.
- Flatpak: `flatpak list --app --columns=application,name,branch,version,installation,active,arch`. Идентификатор учитывает ID приложения, installation, branch и architecture. Commit хранится отдельно от версии приложения.
- Команды выполняются напрямую, с таймаутом 8 секунд и лимитом 8 МиБ для каждого потока. Источники проверяются параллельно; сбой одного не скрывает остальные.
- «Не проверяется» означает отсутствие проверки доступных обновлений. Это не утверждение об актуальности.

В этом этапе нет сохранения истории, ручного добавления, снимков или редактирования конфигов. Они предусмотрены следующими этапами [плана](../../app-config-manager-plan.md). Реальные конфиги DarkShadow и HDR не затрагиваются. Данные каталога пока хранятся только в памяти окна.
