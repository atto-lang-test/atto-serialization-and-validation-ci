/* Linked only into LLVM reference binaries by tests/llvm_parity.mjs.
 *
 * The reference runtime prints from a writer thread. Checked overflow executes
 * llvm.trap without draining that queue, so lines printed before the overflow
 * are lost at random. Drain it with the runtime's own ores_string_panic_flush,
 * then let the trap run again under the default action, so the process still
 * dies from the original signal. The trap is raised synchronously by generated
 * code, never inside the runtime, so calling the flush here cannot deadlock. */
#define _POSIX_C_SOURCE 200809L
#include <signal.h>
#include <stddef.h>

void ores_string_panic_flush(void);

static void on_trap(int sig) {
    /* Reset by hand: macOS ignores SA_RESETHAND for SIGILL and SIGTRAP, and the
     * returning handler would then re-run the trap forever. */
    signal(sig, SIG_DFL);
    ores_string_panic_flush();
}

__attribute__((constructor)) static void install(void) {
    struct sigaction action = {0};
    action.sa_handler = on_trap;
    sigemptyset(&action.sa_mask);
    sigaction(SIGILL, &action, NULL);
    sigaction(SIGTRAP, &action, NULL);
}
