/*
 * Handwritten C source for the task 7.4 E2E pipeline (ТЗ §16.3):
 *
 *   sample.c → c-parser-cli parse → rust-generator-cli generate
 *            → rustc --edition 2021 -D warnings --crate-type lib
 *
 * Kept inside the subset both sides support today: a single function with an
 * empty body. `c-parser` emits `TypeSpecifier` without token children, so the
 * generator reports `W_UNSUPPORTED_CONSTRUCT` (CLI exit code 4) and emits an
 * opaque type marker; the emitted file still compiles warning-free.
 */
void noop(void) {
}
