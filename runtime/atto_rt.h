/* atto_rt.h: runtime contract for C emitted by attoc-c.
 *
 * Generated code includes only this header. It needs nothing beyond C11
 * freestanding headers; I/O and process control live in atto_rt.c.
 *
 * Panic codes match the guest Wasm ABI (atto.browser.guest.v2):
 *   1 = integer overflow, 2 = division by zero.
 *
 * Checked arithmetic has two forms with identical results:
 *   - compiler builtins on gcc and clang;
 *   - portable range checks elsewhere (tcc, CompCert), or when
 *     ATTO_PORTABLE_CHECKED is defined.
 */
#ifndef ATTO_RT_H
#define ATTO_RT_H

#include <stdint.h>
#include <stddef.h>

#define ATTO_PANIC_OVERFLOW 1
#define ATTO_PANIC_DIV_ZERO 2

#if defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L
#define ATTO_NORETURN _Noreturn
#else
#define ATTO_NORETURN
#endif

ATTO_NORETURN void atto_panic(int32_t code);
ATTO_NORETURN void atto_unreachable(void);
void atto_print_i64(int64_t value);
void atto_print_bool(int32_t value);
void atto_print_str(const unsigned char *bytes, uint32_t len);
void atto_print_newline(void);

/* Entry point defined by every generated translation unit. */
int64_t atto_guest_main(void);

#if !defined(ATTO_PORTABLE_CHECKED) && (defined(__GNUC__) || defined(__clang__)) \
    && !defined(__TINYC__) && !defined(__COMPCERT__)
#define ATTO_CHECKED_FORM "builtin"
static inline int64_t atto_add64(int64_t a, int64_t b) {
    int64_t r;
    if (__builtin_add_overflow(a, b, &r)) atto_panic(ATTO_PANIC_OVERFLOW);
    return r;
}
static inline int64_t atto_sub64(int64_t a, int64_t b) {
    int64_t r;
    if (__builtin_sub_overflow(a, b, &r)) atto_panic(ATTO_PANIC_OVERFLOW);
    return r;
}
static inline int64_t atto_mul64(int64_t a, int64_t b) {
    int64_t r;
    if (__builtin_mul_overflow(a, b, &r)) atto_panic(ATTO_PANIC_OVERFLOW);
    return r;
}
#else
#define ATTO_CHECKED_FORM "portable"
static inline int64_t atto_add64(int64_t a, int64_t b) {
    if ((b > 0 && a > INT64_MAX - b) || (b < 0 && a < INT64_MIN - b)) atto_panic(ATTO_PANIC_OVERFLOW);
    return a + b;
}
static inline int64_t atto_sub64(int64_t a, int64_t b) {
    if ((b < 0 && a > INT64_MAX + b) || (b > 0 && a < INT64_MIN + b)) atto_panic(ATTO_PANIC_OVERFLOW);
    return a - b;
}
static inline int64_t atto_mul64(int64_t a, int64_t b) {
    if (a > 0) {
        if (b > 0) { if (a > INT64_MAX / b) atto_panic(ATTO_PANIC_OVERFLOW); }
        else if (b < INT64_MIN / a) atto_panic(ATTO_PANIC_OVERFLOW);
    } else if (a < 0) {
        if (b > 0) { if (a < INT64_MIN / b) atto_panic(ATTO_PANIC_OVERFLOW); }
        else if (b < 0 && a < INT64_MAX / b) atto_panic(ATTO_PANIC_OVERFLOW);
    }
    return a * b;
}
#endif

static inline int64_t atto_neg64(int64_t a) {
    if (a == INT64_MIN) atto_panic(ATTO_PANIC_OVERFLOW);
    return -a;
}
static inline int64_t atto_div64(int64_t a, int64_t b) {
    if (b == 0) atto_panic(ATTO_PANIC_DIV_ZERO);
    if (a == INT64_MIN && b == -1) atto_panic(ATTO_PANIC_OVERFLOW);
    return a / b;
}

#endif /* ATTO_RT_H */
