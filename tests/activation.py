"""Opt-in Windows integration test after scripts/register-url.ps1."""
import ctypes as c
from ctypes import wintypes as w
import os
import unittest
from unittest.mock import patch
import secure


class Execute(c.Structure):
    _fields_ = [
        ("cbSize", w.DWORD), ("fMask", w.ULONG), ("hwnd", w.HWND),
        ("verb", w.LPCWSTR), ("file", w.LPCWSTR), ("params", w.LPCWSTR),
        ("dir", w.LPCWSTR), ("show", c.c_int), ("instance", w.HINSTANCE),
        ("idList", c.c_void_p), ("className", w.LPCWSTR), ("key", w.HKEY),
        ("hotkey", w.DWORD), ("icon", w.HANDLE), ("process", w.HANDLE),
    ]


class Activation(unittest.TestCase):
    def test_launch(self):
        fixture = secure.SecureTest()
        self.addCleanup(fixture.doCleanups)
        fixture.setUp()
        link = fixture.management("keys", "add", "pub.der", fixture.url,
                                  "--ca", "ca.pem").strip().splitlines()[-1]
        shell = c.WinDLL("shell32", use_last_error=True)
        kernel = c.WinDLL("kernel32", use_last_error=True)
        user = c.WinDLL("user32", use_last_error=True)
        info = Execute(c.sizeof(Execute), 0x00000540, None, "open", link, None, None, 1)
        with patch.dict(os.environ, LOCALAPPDATA=str(fixture.work / "account"),
                        NEXPLAY_CACHE=str(fixture.work / "cache")):
            if not shell.ShellExecuteExW(c.byref(info)):
                raise c.WinError(c.get_last_error())
        self.assertTrue(info.process)
        handle = w.HANDLE(info.process)
        self.addCleanup(kernel.CloseHandle, handle)
        pid = kernel.GetProcessId(handle)
        self.assertTrue(pid)
        titles = []

        @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        def find(hwnd, _):
            owner = w.DWORD()
            user.GetWindowThreadProcessId(hwnd, c.byref(owner))
            if owner.value == pid and user.IsWindowVisible(hwnd):
                buf = c.create_unicode_buffer(256)
                user.GetWindowTextW(hwnd, buf, 256)
                if "[signed]" in buf.value:
                    titles.append(buf.value)
                    user.PostMessageW(hwnd, 16, 0, 0)
            return True

        for _ in range(100):
            if kernel.WaitForSingleObject(handle, 100) == 0:
                break
            user.EnumWindows(find, 0)
        self.assertIn("NEXPLAY / [signed] NEXPLAY Wave / 64", titles, fixture.requests)
        self.assertEqual(fixture.requests, ["/manifest.json", "/manifest.sig",
                                            "/game.wasm", "/scene.json"])
        self.assertEqual(kernel.WaitForSingleObject(handle, 5000), 0)
        exit_code = w.DWORD()
        self.assertTrue(kernel.GetExitCodeProcess(handle, c.byref(exit_code)))
        self.assertEqual(exit_code.value, 0)


if __name__ == "__main__":
    unittest.main()
