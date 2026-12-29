#include "guest.c"
#include "vectors.h"

_Static_assert(sizeof(void *) == 4, "requires 32-bit pointers");
volatile uint32_t panic_code;
_Noreturn void atto_panic(int32_t code) {
    panic_code = (uint32_t)code;
    __builtin_trap();
}
_Noreturn void atto_unreachable(void) { __builtin_trap(); }
uint32_t status(void) { return panic_code; }

/* Use volatile inputs to exercise generated operations at runtime. */
uint32_t run(uint32_t failure) {
    panic_code = 0;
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
