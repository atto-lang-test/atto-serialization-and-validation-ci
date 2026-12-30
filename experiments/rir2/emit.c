// Build-time canonical RIR2 to C11 filter. Consume stdout only on success.
// Use binary stdin/stdout. Callers own a writable array of n uint64_t words.
#include <stdio.h>
#include <string.h>

static int decimal(const unsigned char *p) {
    if (p[0] < '0' || p[0] > '9' || p[1] < '0' || p[1] > '9') return -1;
    return 10 * (p[0] - '0') + p[1] - '0';
}

int main(void) {
    unsigned char src[11 + 256 * 6 + 1];
    size_t len = fread(src, 1, sizeof src, stdin);
    if (ferror(stdin)) return 2;
    if (len < 17 || len == sizeof src || (len - 11) % 6 ||
        memcmp(src, "RIR2 ", 5) || src[7] != ' ' || src[10] != '\n') return 1;
    int width = decimal(src + 5), n = decimal(src + 8);
    if ((width != 8 && width != 16 && width != 32 && width != 64) ||
        n < 2 || n > 16) return 1;
    int rows = (int)(len - 11) / 6;
    for (int i = 0; i < rows; ++i) {
        const unsigned char *p = src + 11 + i * 6;
        int a = decimal(p + 1), b = decimal(p + 3);
        if (!memchr("asxw", p[0], 4) || p[5] != '\n' ||
            a < 0 || a >= n || b < 0 || b >= n || a == b) return 1;
    }
    puts("#include <stdint.h>\n#include <stddef.h>");
    for (int inv = 0; inv < 2; ++inv) {
        printf("int rir2_%s(uint64_t *r, size_t n) {\n", inv ? "inverse" : "forward");
        printf("    if (!r || n != %d) return 0;\n", n);
        printf("    const uint64_t mask = UINT64_MAX >> %d;\n", 64 - width);
        puts("    for (size_t i = 0; i < n; ++i) if (r[i] > mask) return 0;");
        for (int i = 0; i < rows; ++i) {
            const unsigned char *p = src + 11 + (inv ? rows - 1 - i : i) * 6;
            int a = decimal(p + 1), b = decimal(p + 3);
            if (*p == 'w')
                printf("    { uint64_t t = r[%d]; r[%d] = r[%d]; r[%d] = t; }\n", a,a,b,b);
            else {
                char op = *p == 'x' ? '^' : ((*p == 'a') != inv ? '+' : '-');
                printf("    r[%d] = (r[%d] %c r[%d]) & mask;\n", a,a,op,b);
            }
        }
        puts("    return 1;\n}");
    }
    return fflush(stdout) || ferror(stdout) ? 2 : 0;
}
