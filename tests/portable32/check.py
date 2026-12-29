"""Compile a checked Atto function and run it on Cortex-M4 and WASM32."""
from pathlib import Path
import itertools
import json
import random
import subprocess
import sys
import tempfile

from elftools.elf.elffile import ELFFile
import unicorn as uc
from unicorn import arm_const as arm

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
    return [r[3] for r in bad]


def thumb(path, errors):
    cpu = uc.Uc(uc.UC_ARCH_ARM, uc.UC_MODE_THUMB | uc.UC_MODE_MCLASS)
    stop = 0xf00000
    cpu.mem_map(0x10000, 0xff0000)
    with path.open("rb") as stream:
        elf = ELFFile(stream)
        if elf.elfclass != 32 or elf["e_machine"] != "EM_ARM":
            raise ValueError("expected ARM32 ELF")
        for seg in elf.iter_segments():
            if seg["p_type"] == "PT_LOAD":
                cpu.mem_write(seg["p_vaddr"], seg.data())
        entry = elf["e_entry"]
        code = elf.get_section_by_name(".symtab").get_symbol_by_name("panic_code")[0]["st_value"]
    for index, expected in enumerate([0, *errors]):
        cpu.reg_write(arm.UC_ARM_REG_SP, stop)
        cpu.reg_write(arm.UC_ARM_REG_LR, stop | 1)
        cpu.reg_write(arm.UC_ARM_REG_R0, index)
        cpu.mem_write(code, bytes(4))
        try:
            cpu.emu_start(entry, stop, count=20000 if index else 50000000)
        except uc.UcError as exc:
            if not expected or exc.errno not in (uc.UC_ERR_INSN_INVALID, uc.UC_ERR_EXCEPTION):
                raise
            if int.from_bytes(cpu.mem_read(code, 4), "little") != expected:
                raise RuntimeError(("wrong ARM panic", index))
        else:
            if expected or cpu.reg_read(arm.UC_ARM_REG_PC) != stop or cpu.reg_read(arm.UC_ARM_REG_R0):
                raise RuntimeError(("ARM failure", index, cpu.reg_read(arm.UC_ARM_REG_R0)))


def run(tmp):
    subprocess.run([ROOT / "target/debug/attoc-c", HERE / "calc.atto", "-o", tmp / "guest.c"], check=True)
    errors = vectors(tmp)
    for target in ["thumb-freestanding-eabi", "wasm32-freestanding"]:
        wasm = target.startswith("wasm")
        output = tmp / ("guest.wasm" if wasm else "guest.elf")
        flags = (["-Wl,--no-entry", "-Wl,--export=run", "-Wl,--export=status"] if wasm else
                 ["-mcpu=cortex_m4", "-Wl,-e,run", "-Wl,--image-base=0x10000"])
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
                try { guest.run(i+1); } catch(e) {
                  if (e instanceof WebAssembly.RuntimeError && guest.status() === expected) return;
                  throw e;
                }
                throw Error('missing panic '+i);
              });
            """, output], input=json.dumps(errors), text=True, check=True)
        else:
            thumb(output, errors)
        print(target, "passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        run(Path(directory))
