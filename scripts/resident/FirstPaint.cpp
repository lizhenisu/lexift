// F-06 diagnostic DLL. The controller passes an existing live Process handle,
// never a PID from the command line. No monitor, desktop DC, picker or hooks.
#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <dwmapi.h>
#include <d3d11.h>
#include <dxgi.h>
#include <winrt/base.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <windows.graphics.capture.interop.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstring>
#include <memory>
#include <thread>
#include <vector>

namespace {
using namespace winrt::Windows::Graphics;
using namespace winrt::Windows::Graphics::Capture;
using Device = winrt::Windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
using PixelFormat = winrt::Windows::Graphics::DirectX::DirectXPixelFormat;
using Access = ::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess;
using i64 = std::int64_t;

struct Binding {
    HANDLE process;
    HWND window;
    DWORD pid, thread;
    int dpi, x, y, width, height, pointerX, pointerY;
};
struct Report {
    i64 arm, baseline, ready, input, sent, field, result, flush, stop;
    i64 heightFrame, matched, received, copied, referenceA, referenceB;
    i64 frameCount, eligible, early, iconDelta, textDelta, captureOffsetAbsMax;
};
static_assert(sizeof(Binding) == 56 && sizeof(Report) == 21 * sizeof(i64));

struct Refused { int stage; };
void check(bool ok, int stage) { if (!ok) throw Refused{stage}; }
void api(HRESULT hr, int stage) { check(SUCCEEDED(hr), stage); }

// SystemRelativeTime is QPC-based, in 100 ns units. Avoid conversion through
// a floating-point wall clock or multiplication of an entire uptime counter.
i64 ticks(i64 qpc) {
    LARGE_INTEGER f{};
    check(qpc > 0 && QueryPerformanceFrequency(&f) && f.QuadPart > 0 &&
        f.QuadPart <= 10000000000LL && qpc / f.QuadPart < 900000000000LL, 10);
    return qpc / f.QuadPart * 10000000 + (qpc % f.QuadPart) * 10000000 / f.QuadPart;
}
i64 now() {
    LARGE_INTEGER t{};
    check(QueryPerformanceCounter(&t) != 0, 10);
    return ticks(t.QuadPart);
}

struct Ownership {
    HWND panel;
    bool found{};
    static BOOL CALLBACK visit(HWND w, LPARAM data) {
        auto& scan = *reinterpret_cast<Ownership*>(data);
        if (w == scan.panel) scan.found = true;
        if (GetWindow(w, GW_OWNER) == scan.panel && (IsWindowEnabled(w) || IsWindowVisible(w)))
            return FALSE;
        return TRUE;
    }
};

struct Guard {
    Binding b{};
    winrt::handle process;
    RECT roi{};
    int split{}, finalHeight{};
    int px(int dip) const { return MulDiv(dip, b.dpi, 96); }
    explicit Guard(Binding const& value) : b(value) {
        check(b.window && b.process && b.pid && b.pid != GetCurrentProcessId() && b.thread &&
            GetProcessId(b.process) == b.pid && (b.dpi == 96 || b.dpi == 120), 11);
        HANDLE pinned{};
        check(DuplicateHandle(GetCurrentProcess(), b.process, GetCurrentProcess(), &pinned,
            PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, FALSE, 0) != FALSE, 41);
        process.attach(pinned);
        finalHeight = px(176);
        check(b.width == px(568) && b.height > finalHeight && b.height <= px(800), 12);
        // Strictly inside the first result. Exclude search text, caret,
        // trailing glyph, footer, translucent corners and shadow.
        roi = {px(22), px(80), px(248), px(112)};
        split = px(58) - roi.left;
        verify(b.height);
    }
    int width() const { return roi.right - roi.left; }
    int height() const { return roi.bottom - roi.top; }
    void verify(int exactHeight = 0) const {
        DWORD pid{};
        HWND h = b.window;
        check(WaitForSingleObject(process.get(), 0) == WAIT_TIMEOUT &&
            GetWindowThreadProcessId(h, &pid) == b.thread && pid == b.pid, 42);
        check(GetForegroundWindow() == h && IsWindowVisible(h) && !IsIconic(h), 43);
        check(GetAncestor(h, GA_ROOT) == h, 44);
        check(!GetWindow(h, GW_CHILD) && IsWindowEnabled(h), 45);
        // This desktop returns NULL for GW_ENABLEDPOPUP even on a valid
        // unowned panel. Require a complete, independent owner enumeration
        // including the panel itself before accepting a no-popup result.
        HWND popup = GetWindow(h, GW_ENABLEDPOPUP);
        check(!popup || popup == h, 46);
        Ownership owners{h};
        check(EnumWindows(Ownership::visit, reinterpret_cast<LPARAM>(&owners)) && owners.found, 47);
        DWORD cloaked{};
        auto style = GetWindowLongW(h, GWL_EXSTYLE);
        check((style & (WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_APPWINDOW)) ==
            (WS_EX_TOOLWINDOW | WS_EX_TOPMOST) &&
            SUCCEEDED(DwmGetWindowAttribute(h, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) && !cloaked, 13);
        POINT origin{}, cursor{};
        RECT client{}, window{};
        check(GetDpiForWindow(h) == static_cast<UINT>(b.dpi) &&
            GetClientRect(h, &client) && GetWindowRect(h, &window) && ClientToScreen(h, &origin) &&
            client.left == 0 && client.top == 0 && client.right == b.width &&
            client.bottom >= finalHeight && client.bottom <= b.height &&
            (!exactHeight || client.bottom == exactHeight), 52);
        check(origin.x == b.x && origin.y == b.y, 53);
        check(origin.x == window.left && origin.y == window.top &&
            window.right - window.left == b.width && window.bottom - window.top == client.bottom, 54);
        check(roi.right < client.right && roi.bottom < client.bottom, 55);
        check(GetCursorPos(&cursor) && cursor.x == b.pointerX && cursor.y == b.pointerY, 14);
        // Ownership of a foreground HWND alone does not exclude a foreign
        // no-activate overlay. Check geometry only, never another window's data.
        int depth = 0;
        for (HWND top = GetWindow(h, GW_HWNDPREV); top; top = GetWindow(top, GW_HWNDPREV)) {
            check(++depth <= 512 && IsWindow(top), 15);
            if (!IsWindowVisible(top) || IsIconic(top)) continue;
            RECT bounds{}, intersection{};
            check(GetWindowRect(top, &bounds) != FALSE, 15);
            if (!IntersectRect(&intersection, &window, &bounds)) continue;
            DWORD hidden{};
            check(SUCCEEDED(DwmGetWindowAttribute(top, DWMWA_CLOAKED, &hidden, sizeof(hidden))) && hidden, 15);
        }
        for (LONG x : {roi.left, roi.right - 1}) {
            for (LONG y : {roi.top, roi.bottom - 1}) {
                check(WindowFromPoint({origin.x+x, origin.y+y}) == h, 15);
            }
        }
        check(GetForegroundWindow() == h && GetWindowThreadProcessId(h, &pid) == b.thread && pid == b.pid, 11);
    }
};

struct Clock {
    winrt::handle timer{CreateWaitableTimerExW(nullptr, nullptr, 2, 0x100002)};
    void wait(int ms) {
        LARGE_INTEGER due{};
        due.QuadPart = -10000LL * ms;
        check(timer && SetWaitableTimer(timer.get(), &due, 0, nullptr, nullptr, FALSE) &&
            WaitForSingleObject(timer.get(), 1000) == WAIT_OBJECT_0, 16);
    }
};

struct Tile {
    i64 stamp{}, received{}, copied{};
    int height{};
    std::vector<std::uint32_t> pixels;
    Tile() = default;
    Tile(Tile const&) = delete;
    Tile& operator=(Tile const&) = delete;
    Tile(Tile&&) noexcept = default;
    ~Tile() {
        if (!pixels.empty()) SecureZeroMemory(pixels.data(), pixels.size() * sizeof(pixels.front()));
    }
};

struct Hardware {
    Guard const& guard;
    Clock clock;
    winrt::com_ptr<ID3D11Device> d3d;
    winrt::com_ptr<ID3D11DeviceContext> context;
    winrt::com_ptr<ID3D11Texture2D> staging;
    Device device{nullptr};
    explicit Hardware(Guard const& g) : guard(g) {
        // Keep the system WGC runtime mapped for asynchronous system teardown.
        HMODULE module = LoadLibraryExW(L"GraphicsCapture.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
        check(module != nullptr, 20);
        HMODULE keep{};
        auto held = GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            reinterpret_cast<LPCWSTR>(module), &keep);
        FreeLibrary(module);
        check(held && keep == module && GraphicsCaptureSession::IsSupported(), 20);
        api(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            nullptr, 0, D3D11_SDK_VERSION, d3d.put(), nullptr, context.put()), 21);
        auto dxgi = d3d.as<IDXGIDevice>();
        winrt::com_ptr<::IInspectable> inspectable;
        api(CreateDirect3D11DeviceFromDXGIDevice(dxgi.get(), inspectable.put()), 21);
        device = inspectable.as<Device>();
        D3D11_TEXTURE2D_DESC desc{};
        desc.Width = g.width();
        desc.Height = g.height();
        desc.MipLevels = desc.ArraySize = desc.SampleDesc.Count = 1;
        desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        api(d3d->CreateTexture2D(&desc, nullptr, staging.put()), 21);
    }
    void read(Direct3D11CaptureFrame const& frame, Tile& tile) {
        const auto r = guard.roi;
        auto access = frame.Surface().as<Access>();
        winrt::com_ptr<ID3D11Texture2D> texture;
        api(access->GetInterface(__uuidof(ID3D11Texture2D), texture.put_void()), 25);
        D3D11_TEXTURE2D_DESC desc{};
        texture->GetDesc(&desc);
        check(desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM &&
            desc.Width >= static_cast<UINT>(r.right) && desc.Height >= static_cast<UINT>(r.bottom), 25);
        D3D11_BOX box{UINT(r.left), UINT(r.top), 0, UINT(r.right), UINT(r.bottom), 1};
        guard.verify();
        context->CopySubresourceRegion(staging.get(), 0, 0, 0, 0, texture.get(), 0, &box);
        context->Flush();
        D3D11_MAPPED_SUBRESOURCE map{};
        auto timeout = now() + 3000000;
        for (;;) {
            auto hr = context->Map(staging.get(), 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT, &map);
            if (hr != DXGI_ERROR_WAS_STILL_DRAWING) { api(hr, 26); break; }
            check(now() < timeout, 26);
            clock.wait(1);
        }
        try {
            guard.verify();
            const auto rowBytes = size_t(guard.width()) * 4;
            check(map.pData && map.RowPitch >= rowBytes, 26);
            tile.pixels.resize(size_t(guard.width()) * guard.height());
            auto source = static_cast<const uint8_t*>(map.pData);
            for (int y = 0; y < guard.height(); ++y) {
                std::memcpy(tile.pixels.data() + size_t(y) * guard.width(), source + size_t(y) * map.RowPitch, rowBytes);
            }
        } catch (...) {
            context->Unmap(staging.get(), 0);
            throw;
        }
        context->Unmap(staging.get(), 0);
        guard.verify();
        tile.copied = now();
        check(std::all_of(tile.pixels.begin(), tile.pixels.end(),
            [](auto p) { return p >> 24 == 255; }), 27);
    }
};

struct Capture {
    Hardware& hw;
    GraphicsCaptureItem item{nullptr};
    Direct3D11CaptureFramePool pool{nullptr};
    GraphicsCaptureSession session{nullptr};
    Capture(Hardware& hardware, int height) : hw(hardware) {
        auto& g = hw.guard;
        auto interop = winrt::get_activation_factory<GraphicsCaptureItem, IGraphicsCaptureItemInterop>();
        g.verify(height);
        api(interop->CreateForWindow(g.b.window, winrt::guid_of<GraphicsCaptureItem>(), winrt::put_abi(item)), 22);
        auto size = item.Size();
        check(size.Width == g.b.width && size.Height == height, 23);
        pool = Direct3D11CaptureFramePool::CreateFreeThreaded(hw.device,
            PixelFormat::B8G8R8A8UIntNormalized, 3, size);
        session = pool.CreateCaptureSession(item);
        session.IsCursorCaptureEnabled(false);
        check(!session.IsCursorCaptureEnabled(), 24);
        g.verify(height);
        session.StartCapture();
    }
    void close() {
        if (session) { session.Close(); session = nullptr; }
        if (pool) { pool.Close(); pool = nullptr; }
    }
    ~Capture() {
        try { if (session) session.Close(); } catch (...) {}
        try { if (pool) pool.Close(); } catch (...) {}
    }
    bool next(Tile& sample, bool required) {
        Direct3D11CaptureFrame frame{nullptr};
        try { frame = pool.TryGetNextFrame(); }
        catch (winrt::hresult_error const& e) {
            if (e.code() == E_BOUNDS) return false;
            throw;
        }
        if (!frame) return false;
        sample.received = now();
        sample.stamp = frame.SystemRelativeTime().count();
        // SystemRelativeTime can denote a compositor boundary *after*
        // dequeue. Keep both clocks, including their signed difference.
        check(sample.stamp > 0 && std::abs(sample.received - sample.stamp) <= 1500000, 28);
        auto size = frame.ContentSize();
        sample.height = size.Height;
        check(size.Width == hw.guard.b.width && size.Height >= hw.guard.finalHeight &&
            size.Height <= hw.guard.b.height, 23);
        // During shrinking the pool keeps its original texture dimensions.
        // Only the unchanged, valid top-left subregion is ever copied.
        if (required || sample.height == hw.guard.finalHeight) hw.read(frame, sample);
        frame.Close();
        return true;
    }
    Tile fresh(int height, i64 since) {
        auto deadline = now() + 20000000;
        while (now() < deadline) {
            hw.guard.verify(height);
            Tile sample;
            if (next(sample, true) && sample.stamp >= since && sample.height == height) return sample;
            hw.clock.wait(2);
        }
        throw Refused{29};
    }
};

bool different(uint32_t a, uint32_t b) {
    for (int shift : {0, 8, 16}) {
        int delta = int((a >> shift) & 255) - int((b >> shift) & 255);
        if (delta < -24 || delta > 24) return true;
    }
    return false;
}

struct Probe {
    Guard guard;
    winrt::handle ready{CreateEventW(nullptr, TRUE, FALSE, nullptr)};
    std::atomic<int> command{0}, error{0};
    Report report{};
    i64 startTick{}, sentTick{}, fieldTick{}, rowTick{}, flushTick{};
    std::thread worker;
    explicit Probe(Binding const& binding) : guard(binding) {}
    ~Probe() {
        command.store(2);
        if (worker.joinable()) worker.join();
    }
    void inspect(Tile const& baseline, Tile const& a, Tile const& b, std::vector<Tile> const& rows) {
        auto& r = report;
        r.input = ticks(startTick);
        r.sent = ticks(sentTick);
        r.field = ticks(fieldTick);
        r.result = ticks(rowTick);
        r.flush = ticks(flushTick);
        r.referenceA = a.stamp;
        r.referenceB = b.stamp;
        check(r.arm <= r.baseline && r.baseline <= r.ready && r.ready <= r.input &&
              r.input <= r.sent && r.sent <= r.field && r.field <= r.result &&
              r.result <= r.flush && r.flush <= r.stop && r.stop < a.stamp && a.stamp < b.stamp, 30);
        check(a.pixels == b.pixels && a.pixels.size() == baseline.pixels.size(), 31);
        for (size_t i=0; i<a.pixels.size(); ++i) {
            if (!different(a.pixels[i], baseline.pixels[i])) continue;
            if (i % guard.width() < static_cast<size_t>(guard.split)) r.iconDelta++;
            else r.textDelta++;
        }
        check(r.iconDelta >= 8 && r.textDelta >= 64, 32);
        i64 prior = r.baseline;
        for (auto const& f : rows) {
            check(f.stamp >= prior, 33);
            prior = f.stamp;
            ++r.frameCount;
            r.captureOffsetAbsMax = std::max(r.captureOffsetAbsMax, std::abs(f.received - f.stamp));
            if (f.stamp < r.sent || f.received < r.sent) {
                if (f.pixels == a.pixels) ++r.early;
                continue;
            }
            if (f.height == guard.finalHeight && !r.heightFrame) r.heightFrame = f.stamp;
            if (f.height == guard.finalHeight) ++r.eligible;
            if (f.pixels == a.pixels) {
                if (!r.matched) {
                    r.matched = f.stamp;
                    r.received = f.received;
                    r.copied = f.copied;
                }
            } else {
                check(!r.matched, 34);
            }
        }
        check(r.early == 0 && r.heightFrame > 0 && r.matched >= r.heightFrame &&
            r.matched <= r.stop && r.sent <= r.received && r.received <= r.copied && r.copied <= r.stop, 35);
    }
    Tile reference(Hardware& hw) {
        hw.clock.wait(50);
        auto start = now();
        Capture capture(hw, guard.finalHeight);
        auto sample = capture.fresh(guard.finalHeight, start);
        capture.close();
        return sample;
    }
    void observe() {
        report.arm = now();
        Hardware hw(guard);
        Capture capture(hw, guard.b.height);
        auto initial = capture.fresh(guard.b.height, report.arm);
        report.baseline = initial.stamp;
        while (now() < report.baseline) hw.clock.wait(1);
        std::vector<Tile> rows;
        rows.reserve(256);
        report.ready = now();
        check(SetEvent(ready.get()) != FALSE, 16);
        while (!command.load()) {
            check(now() - report.ready < 70000000 && rows.size() < 256, 36);
            Tile current;
            if (capture.next(current, false)) rows.push_back(std::move(current));
            else hw.clock.wait(2);
        }
        report.stop = now();
        capture.close();
        if (command.load() == 2) return;
        auto a = reference(hw);
        auto b = reference(hw);
        inspect(initial, a, b, rows);
    }
    void run() noexcept {
        try {
            check(SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) != nullptr, 48);
            winrt::init_apartment(winrt::apartment_type::multi_threaded);
            try { observe(); }
            catch (...) { winrt::uninit_apartment(); throw; }
            winrt::uninit_apartment();
        } catch (Refused const& failure) { error.store(failure.stage); }
          catch (...) { error.store(37); }
        SetEvent(ready.get());
    }
};
}

extern "C" __declspec(dllexport) int __cdecl BeginPaintTrial(
        Binding const* binding, int bytes, void** output) noexcept {
    try {
        check(binding && output && bytes == sizeof(Binding), 1);
        *output = nullptr;
        auto probe = std::make_unique<Probe>(*binding);
        check(bool(probe->ready), 16);
        probe->worker = std::thread(&Probe::run, probe.get());
        check(WaitForSingleObject(probe->ready.get(), 8000) == WAIT_OBJECT_0, 16);
        if (probe->error.load()) return probe->error.load();
        *output = probe.release();
        return 0;
    } catch (Refused const& failure) { return failure.stage; }
      catch (...) { return 37; }
}

extern "C" __declspec(dllexport) int __cdecl EndPaintTrial(
        void* handle, i64 start, i64 sent, i64 field, i64 row, i64 flush, Report* result, int bytes) noexcept {
    auto probe = static_cast<Probe*>(handle);
    if (!probe || !result || bytes != sizeof(Report) || !probe->worker.joinable()) return 1;
    probe->startTick = start;
    probe->sentTick = sent;
    probe->fieldTick = field;
    probe->rowTick = row;
    probe->flushTick = flush;
    probe->command.store(1);
    probe->worker.join();
    *result = probe->report;
    return probe->error.load();
}

extern "C" __declspec(dllexport) void __cdecl ReleasePaintTrial(void* handle) noexcept {
    delete static_cast<Probe*>(handle);
}
