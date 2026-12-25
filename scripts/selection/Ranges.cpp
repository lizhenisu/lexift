// In-process Text Object Model controller. Never attach to a foreign
// window. The UIA consumer is the normal Rust selection worker.
#define NOMINMAX
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <ole2.h>
#include <richedit.h>
#include <richole.h>
#include <tom.h>
#include <wrl/client.h>
#include <string_view>

using Microsoft::WRL::ComPtr;

static bool check_window(HWND field) {
    DWORD owner{};
    if (GetWindowThreadProcessId(field, &owner) != GetCurrentThreadId() ||
        owner != GetCurrentProcessId() || GetFocus() != field ||
        GetForegroundWindow() != GetParent(field)) return false;
    wchar_t cls[48]{}, title[80]{};
    constexpr std::wstring_view prefix = L"Lexift controlled range ";
    if (!GetClassNameW(field, cls, 48) || _wcsicmp(cls, MSFTEDIT_CLASS) ||
        !GetWindowTextW(GetParent(field), title, 80)) return false;
    std::wstring_view text(title);
    if (!text.starts_with(prefix) || text.size() != prefix.size() + 32) return false;
    return text.substr(prefix.size()).find_first_not_of(L"0123456789abcdef") == std::wstring_view::npos;
}

static bool spans(HWND field, bool create, long a, long b, long c, long d) {
    if (create) SendMessageW(field, EM_SETEDITSTYLE, SES_MULTISELECT, SES_MULTISELECT);
    if (!(SendMessageW(field, EM_GETEDITSTYLE, 0, 0) & SES_MULTISELECT)) return false;
    ComPtr<IRichEditOle> rich;
    if (!SendMessageW(field, EM_GETOLEINTERFACE, 0, reinterpret_cast<LPARAM>(rich.GetAddressOf())) ||
        !rich) return false;
    ComPtr<ITextDocument2> doc;
    if (FAILED(rich.As(&doc))) return false;
    ComPtr<ITextSelection2> sel;
    if (FAILED(doc->GetSelection2(&sel)) || !sel) return false;
    if (create && FAILED(sel->AddSubrange(d, c, tomFalse))) return false;
    long size{}, first{}, last{}, second{}, end{};
    return SUCCEEDED(sel->GetCount(&size)) && size == 2 &&
           SUCCEEDED(sel->GetSubrange(0, &first, &last)) && first == a && last == b &&
           SUCCEEDED(sel->GetSubrange(-1, &second, &end)) && second == c && end == d;
}

extern "C" __declspec(dllexport) int __stdcall ConfirmRanges(
    HWND field, int create, int a, int b, int c, int d) {
    if ((create != 0 && create != 1) || !(0 < a && a < b && b < c && c < d && d < 128) ||
        !check_window(field)) return 0;
    if (FAILED(OleInitialize(nullptr))) return 0;
    const bool result = spans(field, create != 0, a, b, c, d);
    OleUninitialize();
    return result && check_window(field);
}
