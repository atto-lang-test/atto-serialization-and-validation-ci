"""Run with python3, a C11 compiler and a POSIX shared library loader."""
import ctypes as ct
import os
from pathlib import Path
from random import Random
import subprocess as sp
import tempfile

cc = [os.getenv('CC', 'cc'), '-std=c11', '-Wall', '-Wextra', '-Werror', '-O2']
rng = Random(91)
word = ct.c_uint64


def check(ok):
    if not ok:
        raise AssertionError('RIR2 mismatch')


with tempfile.TemporaryDirectory() as work:
    tool = Path(work) / 'emit'
    sp.run(cc + [Path(__file__).with_name('emit.c'), '-o', tool], check=True)
    header = b'RIR2 64 02\n'
    for bad in [b'', header, b'RIR2 12 02\na0001\n', b'RIR2 64 17\na0001\n',
                header+b'a0001\n'*257, header+b'a0001\nx0102\n',
                *(header+row for row in (b'a0000\n', b'a0001', b'a0001\r\n',
                                         b'\x000001\n', b'w0/01\n', b'q0001\n'))]:
        p = sp.run([tool], input=bad, stdout=sp.PIPE)
        check(p.returncode == 1 and not p.stdout)
    src = Path(work) / 'fixtures.c'
    profiles = {}
    with src.open('w') as f:
        for width in (8, 16, 32, 64):
            for n in range(2, 17):
                ops = []
                for i in range(256 if n == 16 else n + 4):
                    a, b = rng.sample(range(n), 2)
                    ops.append(('asxw'[i % 4], a, b))
                prefix = f'w{width}n{n}'
                profiles[prefix] = width, n, ops
                program = f'RIR2 {width:02} {n:02}\n' + ''.join(
                    f'{op}{a:02}{b:02}\n' for op, a, b in ops)
                code = sp.check_output([tool], input=program.encode()).decode()
                f.write(code.replace('rir2_', prefix))
    lib = Path(work) / 'fixtures.so'
    sp.run(cc + ['-shared', '-fPIC', src, '-o', lib], check=True)
    image = ct.CDLL(str(lib))
    for prefix, (width, n, ops) in profiles.items():
        mask = (1 << width) - 1
        forward, inverse = [getattr(image, prefix+s) for s in ('forward', 'inverse')]
        for step in (forward, inverse):
            step.argtypes = [ct.POINTER(word), ct.c_size_t]
            buf = (word*n)(*range(n))
            check(not step(None, n) and not step(buf, n-1) and not step(buf, n+1))
            check(list(buf) == list(range(n)))
            if width < 64:
                buf[-1] = mask+1
                before = list(buf)
                check(not step(buf, n) and before == list(buf))
        for k in range(128):
            initial = [mask if not k else rng.getrandbits(width) for _ in range(n)]
            want = initial.copy()
            for op, a, b in ops:
                x, y = want[a], want[b]
                if op == 'w':
                    want[a], want[b] = y, x
                else:
                    want[a] = {'a': x+y, 's': x-y, 'x': x^y}[op] & mask
            buf = (word*n)(*initial)
            check(forward(buf, n) == 1 and list(buf) == want)
            check(inverse(buf, n) == 1 and list(buf) == initial)
            check(inverse(buf, n) and forward(buf, n) and list(buf) == initial)
print('PASS 60 profiles, 7680 inputs, 12 malformed programs')
