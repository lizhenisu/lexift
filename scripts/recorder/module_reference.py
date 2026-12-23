"""Fresh, isolated comparison for the partial Media Foundation load.

No foreign process, DLL path, audio endpoint, window or input API. The test
performs exactly one FreeLibrary per load and observes presence separately.
"""
import ctypes
import json
import time


def observe():
    kernel = ctypes.WinDLL("kernel32.dll", winmode=0x800, use_last_error=True)
    com = ctypes.WinDLL("ole32.dll", winmode=0x800)
    kernel.GetModuleHandleW.argtypes = [ctypes.c_wchar_p]
    kernel.GetModuleHandleW.restype = ctypes.c_void_p
    kernel.LoadLibraryExW.argtypes = [ctypes.c_wchar_p, ctypes.c_void_p, ctypes.c_ulong]
    kernel.LoadLibraryExW.restype = ctypes.c_void_p
    kernel.FreeLibrary.argtypes = [ctypes.c_void_p]
    kernel.FreeLibrary.restype = ctypes.c_int
    com.CoInitializeEx.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
    com.CoInitializeEx.restype = ctypes.c_long
    com.CoUninitialize.argtypes = []
    com.CoUninitialize.restype = None

    def present():
        return [bool(kernel.GetModuleHandleW(name)) for name in ("mfplat.dll", "mfreadwrite.dll")]

    start = present()
    states = []
    for _ in range(3):
        if com.CoInitializeEx(None, 0) < 0:
            raise RuntimeError("MTA")
        try:
            handle = kernel.LoadLibraryExW("mfplat.dll", None, 0x800)
            if not handle:
                raise RuntimeError("platform")
            try:
                before = present()
                absent = kernel.LoadLibraryExW("LexiftFixtureAbsentMedia.dll", None, 0x800)
                status = ctypes.get_last_error()
                if absent:
                    kernel.FreeLibrary(absent)
                    raise RuntimeError("not absent")
            finally:
                released = bool(kernel.FreeLibrary(handle))
        finally:
            com.CoUninitialize()
        states.append(dict(before=before, missing_error=status, released=released, after=present()))
    time.sleep(.25)
    return dict(startup=start, trials=states, settled=present())


if __name__ == "__main__":
    try:
        print(json.dumps(observe()))
    except Exception:
        raise SystemExit("isolated system reference unavailable") from None
