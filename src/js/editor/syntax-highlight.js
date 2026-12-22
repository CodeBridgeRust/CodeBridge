import { languageMap } from '../core/constants.js';
import { escapeHtml } from '../core/utils.js';
import { elements } from '../core/dom.js';
import { showWarning } from '../ui/notification.js';
import { getAreaSelection, setAreaSelection } from './code-area.js';
import { pasteInto } from './paste.js';

// Highlight.js подключён отложенным скриптом: порядок исполнения
// defer-скриптов и ES-модулей не гарантирован (WebKit может выполнить
// модуль раньше), поэтому обращаемся к window.hljs при каждом вызове
function getHljs() {
    return window.hljs;
}

// Кэш предупреждений о неподдерживаемых языках,
// чтобы не забивать консоль на каждом нажатии клавиши
const warnedLanguages = new Set();

// Идёт ли набор composición (IME): во время неё поле не перерисовываем,
// иначе сломаем составление символа
const composing = { input: false, output: false };

/**
 * Перерисовывает одно поле: подсвеченный HTML заменяет содержимое
 * самого editable-элемента (единый текстовый слой), затем возвращает
 * курсор, выделение и позицию скролла.
 * @param {HTMLElement} area - contenteditable-поле
 * @param {string} langValue - значение select с языком
 */
function highlightPanel(area, langValue) {
    const lang = languageMap[langValue] || 'plaintext';
    const hljs = getHljs();
    const text = area.value;

    const wasFocused = document.activeElement === area;
    const selection = wasFocused ? getAreaSelection(area) : null;
    const scrollTop = area.scrollTop;
    const scrollLeft = area.scrollLeft;

    let html = '';
    if (text.trim()) {
        if (!hljs) {
            // Подсветка ещё не загружена — сохраняем текст без разметки
            html = escapeHtml(text);
        } else {
            try {
                if (hljs.getLanguage(lang)) {
                    html = hljs.highlight(text, { language: lang }).value;
                } else if (!warnedLanguages.has(lang)) {
                    warnedLanguages.add(lang);
                    console.warn(`Язык ${lang} не поддерживается Highlight.js`);
                    html = escapeHtml(text);
                } else {
                    html = escapeHtml(text);
                }
            } catch (e) {
                console.warn('Ошибка подсветки:', e);
                html = escapeHtml(text);
            }
        }
    }

    area.innerHTML = html;

    area.scrollTop = scrollTop;
    area.scrollLeft = scrollLeft;

    if (wasFocused && selection) {
        setAreaSelection(area, selection.start, selection.end);
    }
}

/**
 * Полная немедленная подсветка обеих панелей.
 * Используется для программных изменений (файл, перевод, undo, смена языка).
 */
export function updateSyntaxHighlighting() {
    if (!getHljs()) {
        console.warn('Highlight.js не загружен');
        return;
    }

    highlightPanel(elements.inputCode, elements.inputLangSelect.value);
    highlightPanel(elements.outputCode, elements.outputLangSelect.value);
}

// ---- Планировщик подсветки по событиям ввода ----
// Все input-события за один кадр склеиваются в один вызов подсветки,
// причём пересчитывается только панель, в которую печатают.

const pendingPanels = { input: false, output: false };
let highlightFrame = 0;

function flushHighlighting() {
    highlightFrame = 0;

    const doInput = pendingPanels.input && !composing.input;
    const doOutput = pendingPanels.output && !composing.output;
    pendingPanels.input = false;
    pendingPanels.output = false;

    if (!getHljs()) return;

    if (doInput) {
        highlightPanel(elements.inputCode, elements.inputLangSelect.value);
    }
    if (doOutput) {
        highlightPanel(elements.outputCode, elements.outputLangSelect.value);
    }

    // composition ещё не закончилась — перепланируем на следующий кадр
    if (pendingPanels.input || pendingPanels.output) {
        highlightFrame = requestAnimationFrame(flushHighlighting);
    }
}

function scheduleHighlighting(panel) {
    pendingPanels[panel] = true;
    if (highlightFrame) return;
    highlightFrame = requestAnimationFrame(flushHighlighting);
}

export function initSyntaxHighlighting() {
    if (!getHljs()) {
        // Подсветка станет доступна, как только доедет defer-скрипт hljs;
        // обработчики ниже навешиваем в любом случае.
        // К моменту load события все defer-скрипты выполнены
        window.addEventListener('load', () => {
            if (getHljs()) updateSyntaxHighlighting();
        }, { once: true });
    }

    // Fallback для старых WebKit: если plaintext-only не поддерживается,
    // переключаемся в обычный rich-режим (сериализация div/p учитывает)
    [elements.inputCode, elements.outputCode].forEach((area) => {
        area.contentEditable = 'plaintext-only';
        if (area.contentEditable !== 'plaintext-only') area.contentEditable = 'true';
    });

    // Обновление подсветки при вводе текста — через планировщик кадров
    elements.inputCode.addEventListener('input', () => scheduleHighlighting('input'));
    elements.outputCode.addEventListener('input', () => scheduleHighlighting('output'));

    // IME: не перерисовываем поле во время набора Composition
    elements.inputCode.addEventListener('compositionstart', () => { composing.input = true; });
    elements.inputCode.addEventListener('compositionend', () => {
        composing.input = false;
        scheduleHighlighting('input');
    });
    elements.outputCode.addEventListener('compositionstart', () => { composing.output = true; });
    elements.outputCode.addEventListener('compositionend', () => {
        composing.output = false;
        scheduleHighlighting('output');
    });

    // Обновление подсветки при смене языка
    elements.inputLangSelect.addEventListener('change', updateSyntaxHighlighting);
    elements.outputLangSelect.addEventListener('change', updateSyntaxHighlighting);

    // Ctrl+V перехватываем на keydown, до нативной вставки: под Wayland
    // WebKitGTK может выполнить пустую нативную вставку до/вместо DOM
    // paste-события — именно она роняла вебвью. Своя вставка из paste.js
    // детерминирована на всех платформах: пустой буфер даёт уведомление,
    // текст вставляется в курсор.
    document.addEventListener('keydown', (e) => {
        if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
        if (e.key !== 'v' && e.key !== 'V') return;
        const area =
            e.target instanceof Element
                ? e.target.closest('.code-textarea')
                : null;
        if (!area) return;
        e.preventDefault();
        pasteInto(area);
    });

    // Вставка/вырезание тоже проходят через планировщик:
    // input-событие уже придёт, но на случай его отсутствия
    ['inputCode', 'outputCode'].forEach((id, index) => {
        const panel = index === 0 ? 'input' : 'output';
        elements[id].addEventListener('paste', (e) => {
            // Пустой буфер обмена: гасим нативную вставку (пустая вставка
            // приводила к вылету) и показываем всплывающее окно
            let pastedText = '';
            try {
                pastedText = e.clipboardData ? e.clipboardData.getData('text') : '';
            } catch (err) {
                console.warn('Не удалось прочитать буфер обмена:', err);
            }
            if (!pastedText) {
                e.preventDefault();
                showWarning('Буфер обмена пуст — вставлять нечего');
                return;
            }
            scheduleHighlighting(panel);
        });
        elements[id].addEventListener('cut', () => scheduleHighlighting(panel));
    });
}