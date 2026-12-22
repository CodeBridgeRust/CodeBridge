// Единый слой редактора: contenteditable-поле с API, совместимым с textarea.
//
// Раньше код рисовали два слоя (textarea + pre-подсветка), и их метрики
// шрифта могли расходиться — текст «двоилось» и уезжало по строкам.
// Теперь текст один: подсветка перезаписывает содержимое самого поля,
// а курсор/выделение восстанавливаются по символьным смещениям.

// ---- Сериализация DOM поля в обычный текст ----

function serialize(root) {
    let out = '';
    const walk = (node) => {
        for (const child of node.childNodes) {
            if (child.nodeType === Node.TEXT_NODE) {
                out += child.nodeValue;
            } else if (child.nodeName === 'BR') {
                out += '\n';
            } else if (child.nodeType === Node.ELEMENT_NODE) {
                // Блочные вставки (div/p после «богатой» вставки) — разделители строк.
                // Инлайн-span'ы подсветки идут подряд, без разделителей
                const isBlock = child.nodeName === 'DIV' || child.nodeName === 'P';
                if (isBlock && out !== '' && !out.endsWith('\n')) out += '\n';
                walk(child);
            }
        }
    };
    walk(root);
    return out;
}

export function getAreaText(el) {
    return serialize(el);
}

export function setAreaText(el, text) {
    el.textContent = text == null ? '' : String(text);
}

// ---- Абсолютные смещения символов внутри DOM-узлов ----

// Смещение позиции (node, offset) от начала поля в символах
function absoluteOffset(root, node, nodeOffset) {
    let offset = 0;
    const walker = document.createTreeWalker(
        root,
        NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT
    );
    let current;
    while ((current = walker.nextNode())) {
        if (current === node) return offset + nodeOffset;
        if (current.nodeType === Node.TEXT_NODE) {
            offset += current.nodeValue.length;
        } else if (current.nodeName === 'BR') {
            offset += 1;
        }
    }
    return offset;
}

// Позиция (node, offset) по абсолютному смещению; null — пустое поле
function positionFromOffset(root, offset) {
    let remaining = offset;
    const walker = document.createTreeWalker(
        root,
        NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT
    );
    let lastText = null;
    let lastOffset = 0;
    let current;
    while ((current = walker.nextNode())) {
        if (current.nodeType === Node.TEXT_NODE) {
            if (remaining <= current.nodeValue.length) {
                return { node: current, offset: remaining };
            }
            remaining -= current.nodeValue.length;
            lastText = current;
            lastOffset = current.nodeValue.length;
        } else if (current.nodeName === 'BR') {
            if (remaining <= 0) return { node: current, offset: 0 };
            remaining -= 1;
        }
    }
    return lastText ? { node: lastText, offset: lastOffset } : null;
}

// ---- Выделение ----

export function getAreaSelection(el) {
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0) return { start: 0, end: 0 };

    const anchorInside = el.contains(sel.anchorNode);
    const focusInside = el.contains(sel.focusNode);
    if (!anchorInside && !focusInside) return { start: 0, end: 0 };

    // Курсор вне поля (например, в другом редакторе) — считаем выделение пустым
    const anchorNode = anchorInside ? sel.anchorNode : sel.focusNode;
    const anchorOffset = anchorInside ? sel.anchorOffset : sel.focusOffset;
    const focusNode = focusInside ? sel.focusNode : sel.anchorNode;
    const focusOffset = focusInside ? sel.focusOffset : sel.anchorOffset;

    const start = absoluteOffset(el, anchorNode, anchorOffset);
    const end = absoluteOffset(el, focusNode, focusOffset);
    return { start: Math.min(start, end), end: Math.max(start, end) };
}

export function setAreaSelection(el, start, end) {
    if (end == null) end = start;
    const length = getAreaText(el).length;
    const clamp = (n) => Math.max(0, Math.min(length, n));

    const a = positionFromOffset(el, clamp(start));
    const b = positionFromOffset(el, clamp(end));
    if (!a || !b) return;

    if (document.activeElement !== el) {
        el.focus({ preventScroll: true });
    }

    const sel = window.getSelection();
    const range = document.createRange();
    try {
        range.setStart(a.node, a.offset);
        range.setEnd(b.node, b.offset);
        sel.removeAllRanges();
        sel.addRange(range);
    } catch (e) {
        // Позиции могли устареть после перерисовки — ставим курсор в конец
        try {
            sel.collapseToEnd();
        } catch (err) {
            /* поле могло потерять фокус */
        }
    }
}

// ---- Совместимость с textarea API (Proxy) ----

/**
 * Обёртка над contenteditable-полем с API textarea:
 * value / selectionStart / selectionEnd / setSelectionRange().
 * Остальные свойства и методы прозрачно пробрасываются на элемент.
 */
export function wrapCodeArea(el) {
    return new Proxy(el, {
        get(target, prop, receiver) {
            switch (prop) {
                case 'value':
                    return getAreaText(target);
                case 'selectionStart':
                    return getAreaSelection(target).start;
                case 'selectionEnd':
                    return getAreaSelection(target).end;
                case 'setSelectionRange':
                    return (start, end) => setAreaSelection(target, start, end);
                case 'select':
                    return () => setAreaSelection(target, 0, getAreaText(target).length);
                default: {
                    const value = Reflect.get(target, prop, target);
                    return typeof value === 'function' ? value.bind(target) : value;
                }
            }
        },
        set(target, prop, value) {
            if (prop === 'value') {
                setAreaText(target, value);
                // Как у textarea: программная запись value сбрасывает выделение
                if (document.activeElement === target) {
                    setAreaSelection(target, 0, 0);
                }
                return true;
            }
            return Reflect.set(target, prop, value);
        },
    });
}