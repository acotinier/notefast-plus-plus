"""Compare l'ouverture d'un gros fichier entre éditeurs (Windows).

Mesure, pour chaque éditeur, avec la même méthode :
  - le temps entre le lancement et l'apparition d'une fenêtre dont le titre contient le nom du fichier ;
  - la mémoire (working set et mémoire privée) 8 s après.

Usage : python bench/open_bench.py FICHIER [EXE ARGS...]   (voir README, section Performances)
"""
import ctypes
import ctypes.wintypes as wt
import subprocess
import sys
import time
from pathlib import Path

user32 = ctypes.windll.user32
kernel32 = ctypes.windll.kernel32
psapi = ctypes.windll.psapi


class PMC(ctypes.Structure):
    _fields_ = [("cb", wt.DWORD), ("PageFaultCount", wt.DWORD), ("PeakWorkingSetSize", ctypes.c_size_t),
                ("WorkingSetSize", ctypes.c_size_t), ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPagedPoolUsage", ctypes.c_size_t), ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
                ("QuotaNonPagedPoolUsage", ctypes.c_size_t), ("PagefileUsage", ctypes.c_size_t),
                ("PeakPagefileUsage", ctypes.c_size_t), ("PrivateUsage", ctypes.c_size_t)]


def titles(pid):
    out = []

    @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    def cb(hwnd, _):
        p = wt.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
        if p.value == pid and user32.IsWindowVisible(hwnd):
            buf = ctypes.create_unicode_buffer(512)
            user32.GetWindowTextW(hwnd, buf, 512)
            out.append(buf.value)
        return True

    user32.EnumWindows(cb, 0)
    return out


def memory(pid):
    h = kernel32.OpenProcess(0x1000 | 0x0010, False, pid)  # QUERY_LIMITED_INFORMATION | VM_READ
    pmc = PMC()
    pmc.cb = ctypes.sizeof(PMC)
    psapi.GetProcessMemoryInfo(h, ctypes.byref(pmc), pmc.cb)
    kernel32.CloseHandle(h)
    return pmc.WorkingSetSize >> 20, pmc.PrivateUsage >> 20


def run(cmd, name):
    t0 = time.perf_counter()
    p = subprocess.Popen(cmd)
    ready = None
    while time.perf_counter() - t0 < 120:
        if any(name in t for t in titles(p.pid)):
            ready = time.perf_counter() - t0
            break
        time.sleep(0.01)
    time.sleep(float(__import__("os").environ.get("BENCH_WAIT", "8")))
    ws, priv = memory(p.pid)
    p.kill()
    return ready, ws, priv


if __name__ == "__main__":
    f = Path(sys.argv[1]).resolve()
    cmd = sys.argv[2:] + [str(f)]
    ready, ws, priv = run(cmd, f.name)
    print(f"{Path(cmd[0]).name}: fenêtre prête {ready:.2f} s, mémoire {ws} Mo (privée {priv} Mo)")
