// This harness runs only the reviewed, offline example. No desktop is shown,
// no keyboard / clipboard input is sent, and no text is ever extracted.
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

public static class EntryProbe
{
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct Startup {
        public int size;
        public string reserved, desktop, title;
        public int x,y,w,h,cx,cy,fill,flags;
        public short show, cb;
        public IntPtr extra, stdin, stdout, stderr;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct ProcessHandles {public IntPtr process, thread;public uint pid, tid;}
    delegate bool EnumProc(IntPtr wnd, IntPtr arg);
    [DllImport("user32",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern IntPtr CreateDesktop(string name,IntPtr dev,IntPtr mode,uint flags,uint access,IntPtr security);
    [DllImport("user32")] static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("user32")] static extern bool EnumDesktopWindows(IntPtr desk,EnumProc proc,IntPtr arg);
    [DllImport("user32")] static extern bool EnumChildWindows(IntPtr root,EnumProc proc,IntPtr arg);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr w,out uint pid);
    [DllImport("user32",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr w,System.Text.StringBuilder buffer,int max);
    [DllImport("user32")] static extern int GetWindowLongW(IntPtr w,int index);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32")] static extern bool IsWindowEnabled(IntPtr w);
    [DllImport("user32")] static extern bool PostMessageW(IntPtr w,uint msg,IntPtr wp,IntPtr lp);
    [DllImport("user32")] static extern IntPtr SendMessageTimeoutW(IntPtr w,uint msg,IntPtr wp,IntPtr lp,uint flags,uint timeout,out IntPtr data);
    [DllImport("user32",CharSet=CharSet.Unicode,EntryPoint="SendMessageTimeoutW",ExactSpelling=true)]
    static extern IntPtr PutFixture(IntPtr w,uint msg,IntPtr wp,string payload,uint flags,uint timeout,out IntPtr data);
    [DllImport("advapi32",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern bool CredDelete(string name,uint kind,uint flags);
    [DllImport("kernel32",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern bool CreateProcess(string file,IntPtr args,IntPtr pa,IntPtr ta,bool inherit,uint flags,IntPtr env,string cwd,ref Startup si,out ProcessHandles pi);
    [DllImport("kernel32")] static extern uint WaitForSingleObject(IntPtr p,uint ms);
    [DllImport("kernel32")] static extern bool GetExitCodeProcess(IntPtr p,out uint code);
    [DllImport("kernel32")] static extern bool CloseHandle(IntPtr p);
    [DllImport("kernel32")] static extern bool TerminateProcess(IntPtr p,uint code);

    static bool Owned(IntPtr w,uint pid) {
        uint id;
        return GetWindowThreadProcessId(w,out id)!=0 && id==pid;
    }
    static string Class(IntPtr w) {
        var text=new System.Text.StringBuilder(128);
        return GetClassName(w,text,128)==0 ? "" : text.ToString();
    }
    static bool Inspect(IntPtr desk,ProcessHandles pi, bool send, bool finishing, out string summary) {
        IntPtr dialog=IntPtr.Zero, password=IntPtr.Zero;
        int dialogs=0, edits=0, masked=0, locked=0;
        EnumDesktopWindows(desk,(w,unused)=>{
            if(!Owned(w,pi.pid) || !IsWindowVisible(w) || Class(w)!="#32770") return true;
            ++dialogs;dialog=w;
            EnumChildWindows(w,(e,x)=>{
                if(!Owned(e,pi.pid) || !IsWindowVisible(e) || Class(e).ToLowerInvariant()!="edit") return true;
                ++edits;
                int style=GetWindowLongW(e,-16);
                IntPtr glyph;
                if((style&0x20)!=0 && IsWindowEnabled(e) &&
                   SendMessageTimeoutW(e,0xd2,IntPtr.Zero,IntPtr.Zero,2,80,out glyph)!=IntPtr.Zero &&
                   glyph!=IntPtr.Zero) {++masked; password=e;}
                else if(!IsWindowEnabled(e) || (style&0x800)!=0) ++locked;
                return true;
            },IntPtr.Zero);
            return true;
        },IntPtr.Zero);
        summary=String.Format("dialogs={0} edits={1} masked={2} locked={3}",dialogs,edits,masked,locked);
        if(dialogs!=1 || !Owned(dialog,pi.pid)) return false;
        if(finishing) return edits==0 && PostMessageW(dialog,0x10,IntPtr.Zero,IntPtr.Zero);
        if(masked!=1 || edits!=masked+locked || !Owned(password,pi.pid)) return false;
        if(!send) return PostMessageW(dialog,0x10,IntPtr.Zero,IntPtr.Zero);
        // A fixed non-secret value, sent directly to our own masked edit
        // on the new, invisible desktop. Never drive a real entry session.
        IntPtr result;
        if(PutFixture(password,0x0c,IntPtr.Zero,new string('Z',32),2,500,out result)==IntPtr.Zero ||
           result==IntPtr.Zero) throw new InvalidOperationException("Synthetic field unavailable");
        return Owned(dialog,pi.pid) && PostMessageW(dialog,0x111,(IntPtr)1,IntPtr.Zero);
    }
    public static string Run(string exe,bool submit) {
        string file=System.IO.Path.GetFileName(exe);
        if(file!="Lexift-Next-DeepL.exe" && file!="Lexift-Next-DeepSeek.exe")
            throw new ArgumentException("Use the testing entry");
        string folder=System.IO.Path.GetDirectoryName(exe);
        string id=System.IO.Path.GetFileName(folder);
        if(!System.Text.RegularExpressions.Regex.IsMatch(id,"^[a-f0-9]{32}$") ||
           !System.IO.Path.GetDirectoryName(folder).EndsWith(@"\target\translation-keys",StringComparison.Ordinal))
            throw new ArgumentException("Invalid test slot");
        string service=file=="Lexift-Next-DeepL.exe" ? "DeepL" : "DeepSeek";
        string name="LexiftEntry"+Guid.NewGuid().ToString("N");
        // Read and write window objects, create the isolated desktop. Never switch.
        IntPtr desktop=CreateDesktop(name,IntPtr.Zero,IntPtr.Zero,0,0x83,IntPtr.Zero);
        if(desktop==IntPtr.Zero) throw new InvalidOperationException("Private desktop unavailable");
        ProcessHandles pi=new ProcessHandles();
        bool sent=false, completed=false;
        try {
            var si=new Startup { size=Marshal.SizeOf<Startup>(),desktop=name };
            if(!CreateProcess(exe,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero,false,0,IntPtr.Zero,
                    System.IO.Path.GetDirectoryName(exe),ref si,out pi))
                throw new InvalidOperationException("Startup failed");
            var timer=Stopwatch.StartNew();
            string status="waiting";
            while(timer.ElapsedMilliseconds < 6000 && WaitForSingleObject(pi.process,35)==258) {
                string observation;
                if(!Inspect(desktop,pi,submit,sent,out observation)) {
                    if(!sent) status=observation;
                    continue;
                }
                if(!sent) {
                    status=observation;
                    if(submit) { sent=true; continue; }
                }
                uint code;
                if(WaitForSingleObject(pi.process,4000)!=0 || !GetExitCodeProcess(pi.process,out code) || code!=0)
                    throw new InvalidOperationException("Cancellation failed");
                completed=true;
                return status+(submit ? " fixture stored and removed" : " cancelled");
            }
            throw new InvalidOperationException("No verified input dialog: "+status);
        } finally {
            if(pi.thread!=IntPtr.Zero) CloseHandle(pi.thread);
            if(pi.process!=IntPtr.Zero) {
                // The handle came directly from CreateProcess for our own
                // blank probe. Nothing is located by a reused process ID.
                if(WaitForSingleObject(pi.process,100)==258) {
                    TerminateProcess(pi.process,3);
                    WaitForSingleObject(pi.process,3000);
                }
                CloseHandle(pi.process);
            }
            CloseDesktop(desktop);
            // Limited to the synthetic target for this fresh, harness-owned
            // folder. A cancelled form must not have created an entry.
            if(sent || completed) {
                bool existed=CredDelete("LexiftNext.Verification.v1/"+id+"/"+service,1,0);
                if(existed!=sent || (!sent && Marshal.GetLastWin32Error()!=1168))
                    throw new InvalidOperationException("Unexpected session credential result");
            }
        }
    }
}
