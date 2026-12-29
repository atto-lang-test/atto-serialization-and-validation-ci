#include "guest.c"
#include "vectors.h"

_Static_assert(sizeof(void *) * 8 == ADDRESS_BITS, "unexpected guest pointer width");
#ifdef NATIVE_AMD64
#include <setjmp.h>
static jmp_buf resume;
#endif
volatile uint32_t panic_code;
_Noreturn void atto_panic(int32_t code) {
    panic_code = (uint32_t)code;
#ifdef NATIVE_AMD64
    longjmp(resume, 1);
#else
    __builtin_trap();
#endif
}
_Noreturn void atto_unreachable(void) { __builtin_trap(); }
uint32_t status(void) { return panic_code; }

/* Use volatile inputs to exercise generated operations at runtime. */
uint32_t run(uint32_t failure) {
    panic_code = 0;
    if (failure > sizeof negatives / sizeof *negatives) return 1;
    if (failure) {
        volatile const int64_t *v = negatives[failure - 1];
        volatile int64_t result = v[2] == 4 ? atto_div64(v[0], v[1])
                                           : atto_fn0_calc(v[0], v[1], v[2]);
        (void)result;
        return 1;
    }
    if (atto_guest_main() != 42) return 1;
    for (unsigned i = 0; i < sizeof cases / sizeof *cases; ++i) {
        volatile const int64_t *v = cases[i];
        int64_t result = v[2] == 4 ? atto_div64(v[0], v[1])
                                   : atto_fn0_calc(v[0], v[1], v[2]);
        if (result != v[3]) return i + 2;
    }
    return 0;
}

#ifdef NATIVE_AMD64
int main(void) {
    if (run(0)) return 1;
    for (volatile unsigned i = 0; i < sizeof negatives / sizeof *negatives; ++i) {
        if (!setjmp(resume)) {
            (void)run(i + 1);
            return 2;
        }
        if (status() != negatives[i][3]) return 3;
    }
    return 0;
}
#endif
