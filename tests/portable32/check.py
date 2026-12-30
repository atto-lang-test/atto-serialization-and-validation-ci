"""Compile a checked Atto function and run it on eight targets."""
from pathlib import Path
import hashlib
import itertools
import platform
import json
import random
import subprocess
import sys
import tempfile

from elftools.elf.elffile import ELFFile
import unicorn as uc
from unicorn import arm_const as arm, arm64_const as aa, riscv_const as rv

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
MIN, MAX = -(1 << 63), (1 << 63) - 1


def vectors(tmp):
    edges = [MIN, MIN + 1, -(1 << 32), -3037000500, -3, -1, 0, 1, 2, 3,
             3037000499, 3037000500, 1 << 32, MAX - 1, MAX]
    rng = random.Random(32)
    pairs = list(itertools.product(edges, repeat=2))
    pairs += [(rng.randint(MIN, MAX), rng.randint(MIN, MAX)) for _ in range(256)]
    pairs += [(rng.randint(-2**31, 2**31), rng.randint(-2**31, 2**31)) for _ in range(128)]
    ok, bad = [], []
    for a, b in pairs:
        # Modes 0..3 use emitted guest code. Mode 4 tests the helper directly
        # because unrestricted division is rejected by the shared frontend.
        for op in range(5):
            if op == 4 and not b:
                bad.append((a, b, op, 2))
                continue
            d = 3 if op == 3 else b
            if op < 3:
                value = [a + b, a - b, a * b][op]
            else:
                value = abs(a) // abs(d) * (-1 if (a < 0) != (d < 0) else 1)
            if MIN <= value <= MAX:
                ok.append((a, b, op, value))
            else:
                bad.append((a, b, op, 1))

    with (tmp / "vectors.h").open("w") as out:
        for name, rows in (("cases", ok), ("negatives", bad)):
            print("static const volatile int64_t " + name + "[][4] = {", file=out)
            for row in rows:
                print("{" + ",".join("INT64_MIN" if x == MIN else str(x) for x in row) + "},", file=out)
            print("};", file=out)
    print(len(ok), "values and", len(bad), "failures per target")
    for group, rows in (("values", ok), ("failures", bad)):
        print(group, "generated:", sum(r[2] != 4 for r in rows),
              "helper only:", sum(r[2] == 4 for r in rows))
    return ok, bad


# Architecture, mode, ELF machine, pointer bits, stack, return address,
# first argument/result and program counter for each freestanding ABI.
TARGETS = {
    "thumb": (uc.UC_ARCH_ARM, uc.UC_MODE_THUMB | uc.UC_MODE_MCLASS, "EM_ARM", 32,
              arm.UC_ARM_REG_SP, arm.UC_ARM_REG_LR, arm.UC_ARM_REG_R0, arm.UC_ARM_REG_PC),
    "aarch64": (uc.UC_ARCH_ARM64, 0, "EM_AARCH64", 64,
                aa.UC_ARM64_REG_SP, aa.UC_ARM64_REG_LR, aa.UC_ARM64_REG_X0, aa.UC_ARM64_REG_PC),
    "riscv32": (uc.UC_ARCH_RISCV, uc.UC_MODE_RISCV32, "EM_RISCV", 32,
                rv.UC_RISCV_REG_SP, rv.UC_RISCV_REG_RA, rv.UC_RISCV_REG_A0, rv.UC_RISCV_REG_PC),
    "riscv64": (uc.UC_ARCH_RISCV, uc.UC_MODE_RISCV64, "EM_RISCV", 64,
                rv.UC_RISCV_REG_SP, rv.UC_RISCV_REG_RA, rv.UC_RISCV_REG_A0, rv.UC_RISCV_REG_PC),
}


def emulate(path, errors, arch):
    isa, mode, machine, bits, sp, lr, arg, pc = TARGETS[arch]
    cpu = uc.Uc(isa, mode)
    stop = 0xf00000
    cpu.mem_map(0x10000, 0xff0000)
    with path.open("rb") as stream:
        elf = ELFFile(stream)
        if elf.elfclass != bits or elf["e_machine"] != machine or not elf.little_endian:
            raise ValueError(f"expected {bits}-bit little-endian {machine}")
        for seg in elf.iter_segments():
            if seg["p_type"] == "PT_LOAD":
                cpu.mem_write(seg["p_vaddr"], seg.data())
        entry = elf["e_entry"]
        code = elf.get_section_by_name(".symtab").get_symbol_by_name("panic_code")[0]["st_value"]
    for index, expected in enumerate([0, *errors]):
        cpu.reg_write(sp, stop)
        cpu.reg_write(lr, stop | int(arch == "thumb"))
        cpu.reg_write(arg, index)
        cpu.mem_write(code, bytes(4))
        try:
            cpu.emu_start(entry, stop, count=20000 if index else 50000000)
        except uc.UcError as exc:
            if not expected or exc.errno not in (uc.UC_ERR_INSN_INVALID, uc.UC_ERR_EXCEPTION):
                raise
            if int.from_bytes(cpu.mem_read(code, 4), "little") != expected:
                raise RuntimeError((arch, "wrong panic", index))
        else:
            if expected or cpu.reg_read(pc) != stop or cpu.reg_read(arg):
                raise RuntimeError((arch, "unexpected return", index, cpu.reg_read(arg)))


def run(tmp):
    from narrow import link_narrow
    subprocess.run([ROOT / "target/debug/attoc-c", HERE / "calc.atto", "-o", tmp / "guest.c"], check=True)
    ok, bad = vectors(tmp)
    errors = [r[3] for r in bad]
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        raise RuntimeError("native comparison requires Linux AMD64")
    print("emitted C SHA256", hashlib.sha256((tmp / "guest.c").read_bytes()).hexdigest())
    link_narrow(tmp, ROOT / "runtime", ok, bad)
    native = tmp / "amd64"
    subprocess.run(["gcc", "-std=c11", "-O2", "-DADDRESS_BITS=64", "-DNATIVE_AMD64",
                    "-fsanitize=undefined", "-fno-sanitize-recover=all", "-I", tmp,
                    "-I", ROOT / "runtime", HERE / "driver.c", "-o", native], check=True)
    subprocess.run([native], check=True, timeout=30)
    print("amd64-linux passed")
    for target in ["thumb-freestanding-eabi", "aarch64-freestanding-none",
                   "riscv32-freestanding-none", "riscv64-freestanding-none", "wasm32-freestanding"]:
        arch = target.split("-")[0]
        wasm = target.startswith("wasm")
        output = tmp / ("guest.wasm" if wasm else "guest.elf")
        flags = (["-Wl,--no-entry", "-Wl,--export=run", "-Wl,--export=status"] if wasm else
                 ["-Wl,-e,run", "-Wl,--image-base=0x10000"])
        if arch == "thumb":
            flags.append("-mcpu=cortex_m4")
        flags.append("-DADDRESS_BITS=" + str(32 if wasm else TARGETS[arch][3]))
        subprocess.run([sys.executable, "-m", "ziglang", "cc", "-target", target, *flags,
                        "-std=c11", "-O2", "-DATTO_SOFT_I64", "-ffreestanding", "-nostdlib",
                        "-fno-stack-protector", "-I", tmp, "-I", ROOT / "runtime",
                        HERE / "driver.c", "-o", output], check=True)
        if wasm:
            subprocess.run(["node", "-e", """
              const fs = require('node:fs');
              const mod = new WebAssembly.Module(fs.readFileSync(process.argv[1]));
              if (WebAssembly.Module.imports(mod).length) throw Error('unexpected import');
              const guest = new WebAssembly.Instance(mod).exports;
              if (guest.run(0) !== 0) throw Error('wrong value');
              JSON.parse(fs.readFileSync(0)).forEach((expected, i) => {
                const instance = new WebAssembly.Instance(mod).exports;
                try { instance.run(i+1); } catch(e) {
                  if (e instanceof WebAssembly.RuntimeError && instance.status() === expected) return;
                  throw e;
                }
                throw Error('missing panic '+i);
              });
            """, output], input=json.dumps(errors), text=True, check=True)
        else:
            emulate(output, errors, arch)
        print(target, "passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        run(Path(directory))
