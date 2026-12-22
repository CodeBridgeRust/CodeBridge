// Контекстное меню (ПКМ): переопределяет системное меню вебвью.
//
// Меню — один DOM-узел, позиционируется у курсора; состав пунктов
// зависит от контекста:
//   - внутри .code-textarea — Вырезать/Копировать/Вставить/Выделить всё
//     плюс действия приложения (Перевести, Открыть/Очистить для входа,
//     Экспорт для результата);
//   - в остальном интерфейсе — Открыть/Экспорт/Перевести/Настройки.
//
// Действия приложения переиспользуют кнопки тулбара (click()),
// поэтому поведение совпадает с горячими клавишами и тулбаром.

import { elements } from '../core/dom.js';
import {
    getAreaText,
    getAreaSelection,
    setAreaSelection,
    setAreaText,
} from '../editor/code-area.js';
import { updateSyntaxHighlighting } from '../editor/syntax-highlight.js';
import { showWarning } from './notification.js';

let menuEl = null;

// ---------------------------------------------------------------------------
// Построение пунктов
// ---------------------------------------------------------------------------

function addItem(parent, item) {
    if (item.separator) {
        const sep = document.createElement('div');
        sep.className = 'context-menu-separator';
        parent.appendChild(sep);
        return;
    }

    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'context-menu-item';
    btn.setAttribute('role', 'menuitem');
    btn.disabled = !!item.disabled;

    // Не уводить фокус с поля при нажатии — иначе теряется выделение,
    // а Вырезать/Копировать работают именно по нему
    btn.addEventListener('mousedown', (e) => e.preventDefault());

    const label = document.createElement('span');
    label.className = 'context-menu-label';
    label.textContent = item.label;
    btn.appendChild(label);

    if (item.shortcut) {
        const hint = document.createElement('span');
        hint.className = 'context-menu-shortcut';
        hint.textContent = item.shortcut;
        btn.appendChild(hint);
    }

    btn.addEventListener('click', () => {
        closeMenu();
        item.action();
    });

    parent.appendChild(btn);
}

// Есть ли непрерывное выделение внутри поля
function hasSelectionIn(area) {
    const sel = window.getSelection();
    return Boolean(
        sel &&
        sel.rangeCount > 0 &&
        !sel.isCollapsed &&
        area.contains(sel.anchorNode)
    );
}

// Вставка текста в позицию курсора — фолбэк для execCommand('paste')
function insertTextAtSelection(area, text) {
    const { start, end } = getAreaSelection(area);
    const full = getAreaText(area);
    const next = full.slice(0, start) + text + full.slice(end);

    setAreaText(area, next);
    updateSyntaxHighlighting();
    setAreaSelection(area, start + text.length, start + text.length);

    // Чтобы история (Ctrl+Z) увидела изменение
    area.dispatchEvent(new Event('input', { bubbles: true }));
}

async function pasteInto(area) {
    area.focus({ preventScroll: true });

    // 1) Стандартный execCommand — работает под жестом пользователя
    //    в WebKitGTK и WebView2
    try {
        if (document.execCommand('paste')) return;
    } catch (e) {
        // переходим к асинхронному Clipboard API
    }

    // 2) Фолбэк через Clipboard API
    try {
        const text = await navigator.clipboard.readText();
        if (text) insertTextAtSelection(area, text);
    } catch (e) {
        showWarning('Не удалось получить буфер обмена — вставьте через Ctrl+V');
    }
}

function clickToolbar(id) {
    const el = elements[id];
    if (el && !el.disabled) el.click();
}

// Пункты для контекста редактора кода
function editorItems(area) {
    const hasSelection = hasSelectionIn(area);
    const isInput = area.id === 'inputCode';

    const items = [
        {
            label: 'Вырезать',
            shortcut: 'Ctrl+X',
            disabled: !hasSelection,
            action: () => document.execCommand('cut'),
        },
        {
            label: 'Копировать',
            shortcut: 'Ctrl+C',
            disabled: !hasSelection,
            action: () => document.execCommand('copy'),
        },
        {
            label: 'Вставить',
            shortcut: 'Ctrl+V',
            action: () => pasteInto(area),
        },
        {
            label: 'Выделить всё',
            shortcut: 'Ctrl+A',
            action: () =>
                setAreaSelection(area, 0, getAreaText(area).length),
        },
        { separator: true },
        {
            label: 'Перевести',
            shortcut: 'Ctrl+Enter',
            action: () => clickToolbar('translateBtn'),
        },
    ];

    if (isInput) {
        items.push(
            {
                label: 'Открыть файл',
                shortcut: 'Ctrl+O',
                action: () => clickToolbar('openFile'),
            },
            {
                label: 'Очистить ввод',
                action: () => clickToolbar('clearInput'),
            }
        );
    } else {
        items.push({
            label: 'Экспорт результата',
            shortcut: 'Ctrl+S',
            action: () => clickToolbar('exportFile'),
        });
    }

    return items;
}

// Пункты для остального интерфейса
function appItems() {
    return [
        {
            label: 'Открыть файл',
            shortcut: 'Ctrl+O',
            action: () => clickToolbar('openFile'),
        },
        {
            label: 'Экспорт',
            shortcut: 'Ctrl+S',
            action: () => clickToolbar('exportFile'),
        },
        {
            label: 'Перевести',
            shortcut: 'Ctrl+Enter',
            action: () => clickToolbar('translateBtn'),
        },
        { separator: true },
        {
            label: 'Настройки',
            action: () => clickToolbar('openSettings'),
        },
    ];
}

// ---------------------------------------------------------------------------
// Открытие / закрытие / позиционирование
// ---------------------------------------------------------------------------

function closeMenu() {
    if (!menuEl) return;
    menuEl.classList.remove('open');
}

function positionMenu(x, y) {
    const margin = 8;
    const rect = menuEl.getBoundingClientRect();
    const left = Math.max(
        margin,
        Math.min(x, window.innerWidth - rect.width - margin)
    );
    const top = Math.max(
        margin,
        Math.min(y, window.innerHeight - rect.height - margin)
    );
    menuEl.style.left = `${left}px`;
    menuEl.style.top = `${top}px`;
}

function onContextMenu(e) {
    if (!menuEl) return;

    // У нативных select/input остаётся системное меню
    const target = e.target instanceof Element ? e.target : document.body;
    if (target.closest('select, input, textarea')) return;

    e.preventDefault();

    const area = target.closest('.code-textarea');
    const items = area ? editorItems(area) : appItems();

    menuEl.textContent = '';
    items.forEach((item) => addItem(menuEl, item));

    menuEl.classList.add('open');
    positionMenu(e.clientX, e.clientY);

    const first = menuEl.querySelector('.context-menu-item:not(:disabled)');
    if (first) first.focus({ preventScroll: true });
}

function onGlobalPointerDown(e) {
    if (
        menuEl &&
        menuEl.classList.contains('open') &&
        !menuEl.contains(e.target)
    ) {
        closeMenu();
    }
}

function onGlobalKeyDown(e) {
    if (!menuEl || !menuEl.classList.contains('open')) return;

    if (e.key === 'Escape') {
        closeMenu();
        e.preventDefault();
        return;
    }

    // Enter/Space активизируют пункт нативно (это <button>)

    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;

    const items = Array.from(
        menuEl.querySelectorAll('.context-menu-item:not(:disabled)')
    );
    if (!items.length) return;

    let index = items.indexOf(document.activeElement);
    index = e.key === 'ArrowDown' ? index + 1 : index - 1;
    if (index < 0) index = items.length - 1;
    if (index >= items.length) index = 0;
    items[index].focus({ preventScroll: true });
    e.preventDefault();
}

// ---------------------------------------------------------------------------
// Инициализация
// ---------------------------------------------------------------------------

export function initContextMenu() {
    menuEl = document.createElement('div');
    menuEl.className = 'context-menu';
    menuEl.id = 'contextMenu';
    menuEl.setAttribute('role', 'menu');
    document.body.appendChild(menuEl);

    document.addEventListener('contextmenu', onContextMenu);
    document.addEventListener('pointerdown', onGlobalPointerDown, true);
    document.addEventListener('keydown', onGlobalKeyDown, true);
    window.addEventListener('blur', closeMenu);
    window.addEventListener('resize', closeMenu);
}