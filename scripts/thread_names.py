"""Resolve Windows thread descriptions for threads in the benchmark only."""
import ctypes as c
from ctypes import wintypes as w


def describe(ids):
    k=c.WinDLL("kernel32")
    k.OpenThread.restype=w.HANDLE
    k.GetThreadDescription.argtypes=[w.HANDLE,c.POINTER(w.LPWSTR)]
    k.GetProcessIdOfThread.argtypes=[w.HANDLE]
    k.GetThreadPriority.argtypes=[w.HANDLE]
    k.CloseHandle.argtypes=[w.HANDLE]
    k.LocalFree.argtypes=[c.c_void_p]
    names={}
    for pid,tid in ids:
        t=k.OpenThread(0x800,False,tid)
        if not t: continue
        try:
            if k.GetProcessIdOfThread(t)!=pid: continue
            name=w.LPWSTR()
            if k.GetThreadDescription(t,c.byref(name))>=0:
                names[str(tid)]=[pid,name.value,k.GetThreadPriority(t)]
                k.LocalFree(name)
        finally:
            k.CloseHandle(t)
    return names
