/* Links against the compiled unit through its generated header only. */
#include "scale.atto.h"
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "overflow") == 0) {
        printf("%lld\n", (long long)atto_core_scale_scale(INT64_MAX, false));
        return 0; /* Not reached: the overflow panics. */
    }
    if (atto_core_scale_scale(7, false) != 49) return 1;
    if (atto_core_scale_scale(-7, true) != -49) return 2;
    if (!atto_core_scale_is_square_of(81, -9) || atto_core_scale_is_square_of(80, 9)) return 3;
    /* C turns 2 into true before the call, so the guest never sees 2. */
    if (!atto_core_scale_both(2, 4) || atto_core_scale_both(2, 0)) return 4;
    puts("ok");
    return 0;
}
