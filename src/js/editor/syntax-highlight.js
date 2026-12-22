import { languageMap } from '../core/constants.js';
import { escapeHtml } from '../core/utils.js';
import { elements } from '../core/dom.js';
import { showWarning } from '../ui/notification.js';

// Загружаем Highlight.js из глобальной переменной
const hljs = window.hljs;
let scrollSyncEnabled = true;

export function setScrollSyncEnabled(value) {
    scrollSyncEnabled = value;
}

// Кэш предупреждений о неподдерживаемых языках,
// чтобы не забивать консоль на каждом нажатии клавиши
const warnedLanguages = new Set();

/**
 * Подсвечивает одну панель, сохраняя позицию скролла.
 * @param {HTMLTextAreaElement} textarea
 * @param {HTMLElement} preview
 * @param {string} langValue - значение select с языком
 */
function highlightPanel(textarea, preview, langValue) {
    const scrollTop = textarea.scrollTop;
    const scrollLeft = textarea.scrollLeft;

    const lang = languageMap[langValue] || 'plaintext';
    const text = textarea.value;

    if (text.trim()) {
        try {
            if (hljs.getLanguage(lang)) {
                preview.innerHTML = hljs.highlight(text, { language: lang }).value;
            } else if (!warnedLanguages.has(lang)) {
                warnedLanguages.add(lang);
                console.warn(`Язык ${lang} не поддерживается Highlight.js`);
                preview.innerHTML = escapeHtml(text);
            } else {
                preview.innerHTML = escapeHtml(text);
            }
        } catch (e) {
            console.warn('Ошибка подсветки:', e);
            preview.innerHTML = escapeHtml(text);
        }
    } else {
        preview.innerHTML = '';
    }

    textarea.scrollTop = scrollTop;
    textarea.scrollLeft = scrollLeft;
}

/**
 * Полная немедленная подсветка обеих панелей.
 * Используется для программных изменений (файл, перевод, undo, смена языка).
 */
export function updateSyntaxHighlighting() {
    if (!hljs) {
        console.warn('Highlight.js не загружен');
        return;
    }

    // Сохраняем позиции скролла
    const inputScrollTop = elements.inputCode.scrollTop;
    const inputScrollLeft = elements.inputCode.scrollLeft;
    const outputScrollTop = elements.outputCode.scrollTop;
    const outputScrollLeft = elements.outputCode.scrollLeft;

    highlightPanel(elements.inputCode, elements.inputCodePreview, elements.inputLangSelect.value);
    highlightPanel(elements.outputCode, elements.outputCodePreview, elements.outputLangSelect.value);

    // Восстанавливаем позиции скролла
    scrollSyncEnabled = false;
    elements.inputCode.scrollTop = inputScrollTop;
    elements.inputCode.scrollLeft = inputScrollLeft;
    elements.outputCode.scrollTop = outputScrollTop;
    elements.outputCode.scrollLeft = outputScrollLeft;

    // Синхронизируем preview
    syncScroll();
    scrollSyncEnabled = true;
}

// ---- Планировщик подсветки по событиям ввода ----
// Все input-события за один кадр склеиваются в один вызов подсветки,
// причём пересчитывается только панель, в которую печатают.

const pendingPanels = { input: false, output: false };
let highlightFrame = 0;

function flushHighlighting() {
    highlightFrame = 0;

    const doInput = pendingPanels.input;
    const doOutput = pendingPanels.output;
    pendingPanels.input = false;
    pendingPanels.output = false;

    if (!hljs) return;

    if (doInput) {
        highlightPanel(elements.inputCode, elements.inputCodePreview, elements.inputLangSelect.value);
    }
    if (doOutput) {
        highlightPanel(elements.outputCode, elements.outputCodePreview, elements.outputLangSelect.value);
    }

    // Синхронизируем preview с скроллом textareas
    syncScroll();
}

function scheduleHighlighting(panel) {
    pendingPanels[panel] = true;
    if (highlightFrame) return;
    highlightFrame = requestAnimationFrame(flushHighlighting);
}

export function syncScroll() {
    if (!scrollSyncEnabled) return;

    // Синхронизация для левой колонки
    const leftContainer = elements.inputCode.closest('.code-container');
    const leftPreview = leftContainer.querySelector('.code-preview');
    if (leftPreview) {
        leftPreview.scrollTop = elements.inputCode.scrollTop;
        leftPreview.scrollLeft = elements.inputCode.scrollLeft;
    }

    // Синхронизация для правой колонки
    const rightContainer = elements.outputCode.closest('.code-container');
    const rightPreview = rightContainer.querySelector('.code-preview');
    if (rightPreview) {
        rightPreview.scrollTop = elements.outputCode.scrollTop;
        rightPreview.scrollLeft = elements.outputCode.scrollLeft;
    }
}

export function initSyntaxHighlighting() {
    if (!hljs) {
        console.warn('Highlight.js не загружен');
        return;
    }

    // Обновление подсветки при вводе текста — через планировщик кадров
    elements.inputCode.addEventListener('input', () => scheduleHighlighting('input'));
    elements.outputCode.addEventListener('input', () => scheduleHighlighting('output'));

    // Обновление подсветки при смене языка
    elements.inputLangSelect.addEventListener('change', updateSyntaxHighlighting);
    elements.outputLangSelect.addEventListener('change', updateSyntaxHighlighting);

    // Синхронизация скролла
    elements.inputCode.addEventListener('scroll', () => {
        if (scrollSyncEnabled) {
            requestAnimationFrame(syncScroll);
        }
    });

    elements.outputCode.addEventListener('scroll', () => {
        if (scrollSyncEnabled) {
            requestAnimationFrame(syncScroll);
        }
    });

    // Вставка/вырезание тоже проходят через планировщик:
    // input-событие уже придёт, но на случай его отсутствия
    ['inputCode', 'outputCode'].forEach((id, index) => {
        const panel = index === 0 ? 'input' : 'output';
        elements[id].addEventListener('paste', (e) => {
            // Пустой буфер обмена: показываем подсказку, а не «молчащую» вставку
            let pastedText = '';
            try {
                pastedText = e.clipboardData ? e.clipboardData.getData('text') : '';
            } catch (err) {
                console.warn('Не удалось прочитать буфер обмена:', err);
            }
            if (!pastedText) {
                showWarning('Буфер обмена пуст — вставлять нечего');
            }
            scheduleHighlighting(panel);
        });
        elements[id].addEventListener('cut', () => scheduleHighlighting(panel));
    });
}