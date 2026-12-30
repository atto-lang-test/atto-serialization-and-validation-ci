"""Compile and link the emitted arithmetic guest. Exercise direct entries on simulated CPUs."""
from micro import execute
import os
from pathlib import Path
import subprocess
from elftools.elf.elffile import ELFFile


def link_narrow(tmp, runtime, ok, bad):
    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()
    linker = Path(sysroot) / "lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
    clang = os.environ.get("ATTO_CLANG", "clang-19")
    harness = tmp / "narrow.c"
    harness.write_text(r"""
#include "guest.c"
_Static_assert(sizeof(int)==2 && sizeof(void*)==2, "small ABI");
_Static_assert(_Alignof(void*)==ALIGN && _Alignof(int64_t)==ALIGN, "alignment");
/* Keep the operand and operation choices live even at -Os. */
int64_t evaluate(int64_t a, int64_t b, int64_t op) {
    return atto_fn0_calc(a, b, op);
}
/* Simulator SRAM at 0x200: three inputs, output, then one status byte. */
#define IO ((volatile int64_t *)0x200)
#define STATUS (*(volatile uint8_t *)0x220)
__attribute__((noinline, noreturn)) void finished(void) {
    for (;;) { __asm__ volatile (""); }
}
_Noreturn void atto_panic(int32_t code) {
    STATUS = (uint8_t)code;
    finished();
}
_Noreturn void start(void) {
    int64_t a = IO[0], b = IO[1], op = IO[2];
    IO[3] = op == 4 ? atto_div64(a, b) : evaluate(a, b, op);
    STATUS = 0;
    finished();
}
""")
    for target, flags, machine, align in [
        ("avr", ["-mmcu=atmega328p"], "EM_AVR", 1),
        ("msp430-none-elf", [], "EM_MSP430", 2),
    ]:
        obj, image = tmp / (target + ".o"), tmp / (target + ".elf")
        subprocess.run([clang, "-target", target, *flags, "-Os", "-Werror", "-std=c11",
                        "-ffreestanding", "-DATTO_SOFT_I64", f"-DALIGN={align}",
                        "-I", runtime, "-c", harness, "-o", obj], check=True)
        subprocess.run([linker, "-flavor", "gnu", "--no-undefined", "--image-base=0", "-Ttext=0x4000",
                        "-e", "start", obj, "-o", image], check=True)
        with image.open("rb") as stream:
            elf = ELFFile(stream)
            if (elf["e_type"], elf["e_machine"], elf.little_endian) != ("ET_EXEC", machine, True):
                raise RuntimeError(f"{target}: incompatible ELF")
            symbols = elf.get_section_by_name(".symtab")
            for symbol in symbols.iter_symbols():
                if symbol.name and symbol["st_shndx"] == "SHN_UNDEF":
                    raise RuntimeError(f"{target}: unresolved {symbol.name}")
            for name in ("evaluate", "atto_guest_main", "atto_panic", "start", "finished"):
                matches = symbols.get_symbol_by_name(name) or []
                if len(matches) != 1 or matches[0]["st_info"]["type"] != "STT_FUNC" or not matches[0]["st_size"]:
                    raise RuntimeError(f"{target}: missing function {name}")
                if name == "start" and matches[0]["st_value"] != elf["e_entry"]:
                    raise RuntimeError(f"{target}: wrong entry")
            execute(tmp, target, elf, ok, bad)
