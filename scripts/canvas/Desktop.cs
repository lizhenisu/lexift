using System;
using System.Diagnostics;
using System.Collections.Generic;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Threading;

// Test driver for a bounded region of a synthetic window. Real pointer messages
// are routed by Windows. No SendMessage, injected WndProc or app-side screenshot.
public static class Desktop
{
    [StructLayout(LayoutKind.Sequential)]
    public struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)]
    struct Mouse { public int X, Y, Data; public uint Flags, Time; public IntPtr Tag; }
    [StructLayout(LayoutKind.Sequential)]
    struct Input { public int Type; public Mouse Mouse; }

    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool AllowSetForegroundWindow(int pid);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] public static extern int GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int vk);
    [DllImport("user32.dll")] static extern bool GetCursorPos(out Point point);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll", SetLastError=true)] static extern uint SendInput(uint count, Input[] inputs, int size);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr hwnd);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr hwnd, IntPtr dc);
    [DllImport("gdi32.dll")] static extern uint GetPixel(IntPtr dc, int x, int y);
    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleBitmap(IntPtr dc,int width,int height);
    [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc,IntPtr image);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr image);
    [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
    [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr dest,int x,int y,int width,int height,IntPtr source,int fromX,int fromY,int rop);
    [DllImport("dwmapi.dll")] public static extern int DwmFlush();

    public static int At(int x, int y)
    {
        GetWindowThreadProcessId(WindowFromPoint(new Point{X=x,Y=y}), out var pid);
        return pid;
    }
    public static Point Cursor() {
        if (!GetCursorPos(out Point point)) throw new Win32Exception();
        return point;
    }
    public static void Move(int x, int y, int pid) {
        if (At(x,y)!=pid) throw new InvalidOperationException("Pointer target changed");
        if (!SetCursorPos(x,y)) throw new Win32Exception();
    }
    public static void Send(uint flags, int pid, int data=0)
    {
        var p=Cursor();
        if (flags!=4 && At(p.X,p.Y)!=pid) throw new InvalidOperationException("Unexpected pointer target");
        if (flags!=4) {
            foreach (int key in new[]{16,17,18,91,92}) {
                if (GetAsyncKeyState(key)<0) throw new InvalidOperationException("Modifier pressed");
            }
        }
        Input[] input = { new Input{Mouse=new Mouse{Flags=flags,Data=data}} };
        if (SendInput(1,input,Marshal.SizeOf<Input>())!=1) throw new Win32Exception();
    }

    // Read all bits with one desktop transfer. Separate GetPixel calls against
    // the screen can combine two adjacent frames into a nonexistent number.
    public static List<long[]> Watch(int left,int top,double scale,int owner,int total,int timeout)
    {
        var history=new List<long[]>();
        var timer=Stopwatch.StartNew();
        var dc=GetDC(IntPtr.Zero);
        var mem=CreateCompatibleDC(dc);
        int width=(int)(224*scale);
        var bitmap=CreateCompatibleBitmap(dc,width,1);
        var old=SelectObject(mem,bitmap);
        try {
            while(timer.ElapsedMilliseconds<timeout) {
                if (At(left+(int)(196*scale),top+(int)(48*scale))!=owner) break;
                if (!BitBlt(mem,0,0,width,1,dc,left+(int)(184*scale),top+(int)(48*scale),0x00CC0020))
                    throw new Win32Exception();
                int value=0;
                for(int bit=0;bit<8;bit++) {
                    uint color=GetPixel(mem,(int)((12+bit*28)*scale),0);
                    if(color==0xFFFFFFFF) throw new Win32Exception();
                    int luma=(int)(color&255);
                    if(luma>225) value |= 1<<bit;
                    else if(luma>25) { value=-1; break; }
                }
                if(value>=0 && (history.Count==0 || history[history.Count-1][1]!=value))
                    history.Add(new[]{timer.ElapsedTicks*1000000/Stopwatch.Frequency,(long)value});
                if(value==total)break;
                Thread.Sleep(1);
            }
        } finally {
            SelectObject(mem,old);
            DeleteObject(bitmap);
            DeleteDC(mem);
            ReleaseDC(IntPtr.Zero,dc);
        }
        return history;
    }
}
