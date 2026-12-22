// Вставка из буфера обмена в редакторские поля.
//
// Единая точка для Ctrl+V (перехват на keydown), контекстного меню
// «Вставить» и фолбэков. Пустой буфер распознаётся до нативной вставки:
// пустая нативная вставка под Wayland роняла вебвью, поэтому вставка
// всегда своя — text вставляется в позицию курсора, пустой буфер даёт
// всплывающее уведомление.

import {
    getAreaText,
    getAreaSelection,
    setAreaText,
    setAreaSelection,
} from './code-area.js';
import { showWarning } from '../ui/notification.js';

const { invoke } = window.__TAURI__.core;

// Чтение буфера обмена: сначала нативный мост (GTK-clipboard), затем
// Web Clipboard API. Строка (в т.ч. пустая) — буфер прочитан;
// null — прочитать не удалось.
async function readClipboardText() {
    try {
        const text = await invoke('clipboard_read_text');
        if (typeof text === 'string') return text;
    } catch (e) {
        // мост недоступен — переходим к Clipboard API
    }
    try {
        return await navigator.clipboard.readText();
    } catch (e) {
        return null;
    }
}

// Вставка текста в позицию курсора. Подсветку и историю (undo) подхватывает
// штатный планировщик: здесь диспетчеризуется обычное input-событие.
export function insertTextAtSelection(area, text) {
    const { start, end } = getAreaSelection(area);
    const full = getAreaText(area);
    const next = full.slice(0, start) + text + full.slice(end);

    setAreaText(area, next);
    setAreaSelection(area, start + text.length, start + text.length);
    area.dispatchEvent(new Event('input', { bubbles: true }));
}

/**
 * Вставить буфер обмена в поле: текст — в позицию курсора,
 * пустой буфер — уведомление.
 * @param {HTMLElement} area - contenteditable-поле
 */
export async function pasteInto(area) {
    area.focus({ preventScroll: true });

    // 1) Читаем буфер сами: пустой буфер распознаём до нативной вставки
    const text = await readClipboardText();
    if (text !== null) {
        if (!text) {
            showWarning('Буфер обмена пуст — вставлять нечего');
            return;
        }
        insertTextAtSelection(area, text);
        return;
    }

    // 2) Фолбэк через execCommand — работает под жестом пользователя
    //    в WebKitGTK и WebView2; пустой буфер обработает обработчик paste
    try {
        if (document.execCommand('paste')) return;
    } catch (e) {
        // вставка не сработала
    }

    showWarning('Не удалось получить буфер обмена — вставьте через Ctrl+V');
}