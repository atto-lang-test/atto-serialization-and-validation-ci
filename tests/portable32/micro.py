"""Direct-entry simulated CPU tests. Each vector gets a fresh machine."""
from pathlib import Path
import struct
import subprocess

HERE = Path(__file__).resolve().parent
SENTINEL = 0x1122334455667788


def cases(ok, bad):
    for a, b, op, value in ok:
        yield (a, b, op), (value, 0)
    for a, b, op, status in bad:
        yield (a, b, op), (SENTINEL, status)


def execute(tmp, target, elf, ok, bad):
    text = elf.get_section_by_name(".text")
    entry = elf["e_entry"]
    stop = elf.get_section_by_name(".symtab").get_symbol_by_name("finished")[0]["st_value"]
    code = text.data()
    if text["sh_addr"] != 0x4000 or not 0 < len(code) <= 0x4000:
        raise RuntimeError("unexpected text layout")
    for addr in (entry, stop):
        if not 0x4000 <= addr < 0x4000 + len(code):
            raise RuntimeError("entry outside code")
    (tmp / "code.bin").write_bytes(code)
    if target == "avr":
        subprocess.run(["cc", "-std=gnu11", "-O2", HERE / "simavr_runner.c",
                        "-lsimavr", "-o", tmp / "simavr_runner"], check=True)
    for count, (args, expected) in enumerate(cases(ok, bad), 1):
        data = struct.pack("<qqqqB", *args, SENTINEL, 255)
        if target == "avr":
            result = subprocess.check_output(["./simavr_runner", "code.bin", hex(entry), hex(stop)],
                                             cwd=tmp, input=data, timeout=5)
        else:
            (tmp / "input.bin").write_bytes(data)
            out = tmp / "output.bin"
            out.unlink(missing_ok=True)
            subprocess.run(["mspdebug", "-n", "sim", "load_raw code.bin 0x4000",
                            "load_raw input.bin 0x200", "set r1 0x3000", f"set r0 {entry:#x}",
                            f"setbreak {stop:#x}", "run", "save_raw 0x218 9 output.bin"],
                           cwd=tmp, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                           timeout=5, check=True)
            result = out.read_bytes()
        if result != struct.pack("<qB", *expected):
            raise RuntimeError((target, args, expected, result.hex()))
    print(target, count, "simulated cases passed")
