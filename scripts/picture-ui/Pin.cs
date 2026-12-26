using System;
using System.Runtime.InteropServices;
using System.Threading;

namespace Lexift.PictureTests
{
    // No window discovery: the caller already has handles from the exact test PID.
    public static class Pin
    {
        [StructLayout(LayoutKind.Sequential)] struct Point { public int X,Y; }
        [StructLayout(LayoutKind.Explicit,Size=40)] struct Input {
            [FieldOffset(0)] public uint Type;
            [FieldOffset(8)] public ushort Key;
            [FieldOffset(12)] public uint Up;
            [FieldOffset(16)] public int Delta;
            [FieldOffset(20)] public uint Flags;
        }
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd,out uint owner);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr process,uint flags);
        [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr hwnd,int index);
        [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr hwnd,uint msg,IntPtr w,IntPtr l);
        public static int Hit(int pid,IntPtr hwnd,int x,int y) {
            Owned(pid,hwnd);
            return (int)SendMessageW(hwnd,0x84,IntPtr.Zero,(IntPtr)((y<<16)|(x&0xffff)));
        }
        [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point at);
        [DllImport("user32.dll")] static extern bool GetCursorPos(out Point at);
        [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll")] static extern bool SetCursorPos(int x,int y);
        [DllImport("user32.dll")] static extern uint SendInput(uint count,Input[] input,int size);

        [DllImport("user32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)] static extern IntPtr GetPropW(IntPtr hwnd,string key);
        [DllImport("user32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)]
        static extern IntPtr CreateWindowExW(uint style,string cls,string title,uint flags,int x,int y,int w,int h,IntPtr owner,IntPtr menu,IntPtr instance,IntPtr data);
        [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int w,int h,uint flags);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr hwnd);
        [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr hwnd,uint command);
        [StructLayout(LayoutKind.Explicit,Size=48)] struct Message {
            [FieldOffset(0)] public IntPtr Target;
            [FieldOffset(8)] public uint Id;
            [FieldOffset(16)] public UIntPtr Keys;
        }
        [DllImport("user32.dll")] static extern bool PeekMessageW(out Message message,IntPtr hwnd,uint first,uint last,uint remove);
        [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref Message message);

        private delegate bool Enumerate(IntPtr hwnd,IntPtr unused);
        [DllImport("user32.dll")] static extern bool EnumWindows(Enumerate callback,IntPtr data);
        [DllImport("user32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)] static extern int GetWindowTextW(IntPtr hwnd,System.Text.StringBuilder text,int max);
        public static IntPtr[] VisiblePins(int pid,string title) {
            var handles=new System.Collections.Generic.List<IntPtr>();
            EnumWindows((h,u)=>{
                if(GetWindowThreadProcessId(h,out var owner)==0 || owner!=pid || !IsWindowVisible(h))return true;
                var buffer=new System.Text.StringBuilder(128);
                if(GetWindowTextW(h,buffer,128)>0 && buffer.ToString()==title &&
                    GetWindowThreadProcessId(h,out owner)!=0 && owner==pid) handles.Add(h);
                return true;
            },IntPtr.Zero);
            return handles.ToArray();
        }
        public static bool Topmost(int pid,IntPtr hwnd) {
            Owned(pid,hwnd);
            return (GetWindowLongW(hwnd,-20)&8)!=0;
        }
        public static bool Transparent(int pid,IntPtr hwnd) {
            Owned(pid,hwnd);
            return (GetWindowLongW(hwnd,-20)&0x80020)==0x80020;
        }
        public static int EdgeFlags(int pid,IntPtr pin,string side) {
            Owned(pid,pin);
            IntPtr strip=GetPropW(pin,"LexiftNext.PinShadow."+side);
            if(strip==IntPtr.Zero)return 0;
            Owned(pid,strip);
            return (Topmost(pid,pin)?1:0) | (Topmost(pid,strip)?2:0) |
                (IsWindowVisible(strip)?4:0) | (Transparent(pid,strip)?8:0) |
                (GetWindow(strip,4)==pin?16:0) | (Passive(pid,strip)?32:0);
        }
        public static IntPtr Edge(int pid,IntPtr pin,string side,bool visible) {
            Owned(pid,pin);
            IntPtr strip=GetPropW(pin,"LexiftNext.PinShadow."+side);
            if(strip==IntPtr.Zero) return strip;
            if(!Passive(pid,strip) || !Transparent(pid,strip) || GetWindow(strip,4)!=pin ||
                IsWindowVisible(strip)!=visible || Topmost(pid,pin)!=Topmost(pid,strip))
                throw new InvalidOperationException("invalid edge policy");
            return strip;
        }

        // Only this test process's own opaque STATIC receives pointer messages.
        // Abort before input if the real hit target or the foreground changed.
        public static void VerifyInputBelow(int pid,IntPtr pin,IntPtr source,int x,int y) {
            Verify(pid,pin,source);
            Idle();
            IntPtr below=CreateWindowExW(0x80,"STATIC","",0x80000105,x-50,y-50,160,160,
                IntPtr.Zero,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero);
            if(below==IntPtr.Zero)throw new InvalidOperationException("test surface");
            try {
                // Keep the receiver at the top of the normal band. Windows
                // can insert unrelated hidden HWNDs between two visible ones,
                // so adjacency alone does not establish visual stacking.
                if(!SetWindowPos(below,new IntPtr(-2),x-50,y-50,160,160,0x40) || !SetForegroundWindow(below) ||
                    !SetWindowPos(below,new IntPtr(-2),x-50,y-50,160,160,0x10))
                    throw new InvalidOperationException("controlled focus");
                void Confirm(int dx,int dy) {
                    IdleForTarget();
                    if (!GetCursorPos(out var actual) || actual.X!=x+dx || actual.Y!=y+dy || WindowFromPoint(actual)!=below)
                        throw new InvalidOperationException("passthrough target changed");
                }
                void IdleForTarget() {
                    Owned(Environment.ProcessId,below);
                    if(!Transparent(pid,pin))throw new InvalidOperationException("lost passthrough policy");
                    if(!Topmost(pid,pin) || Topmost(Environment.ProcessId,below))
                        throw new InvalidOperationException("wrong receiver band");
                    if(GetForegroundWindow()!=below)throw new InvalidOperationException("receiver not active");
                }
                int observed=0;
                void Receive(int flags) {
                    var deadline=Environment.TickCount64+1250;
                    while (Environment.TickCount64<=deadline) {
                        while(PeekMessageW(out var message,below,0,0,1)) {
                            if(message.Target!=below)throw new InvalidOperationException("not our receiver");
                            switch(message.Id) {
                                case 0x201:observed|=1;break;
                                case 0x202:observed|=2;break;
                                case 0x204:observed|=4;break;
                                case 0x205:observed|=8;break;
                                case 0x20a:observed|=16;break;
                                case 0x200:if(((ulong)message.Keys&1)!=0)observed|=32;break;
                            }
                            if(message.Id<0x200 || message.Id>0x20e)DispatchMessageW(ref message);
                        }
                        if((observed&flags)==flags)return;
                        Thread.Sleep(4);
                    }
                    throw new InvalidOperationException("missing controlled mouse message");
                }
                if(!SetCursorPos(x,y))throw new InvalidOperationException("pointer");
                Thread.Sleep(65);
                Receive(0);
                Confirm(0,0);
                Idle();
                Send(new Input{Flags=2});
                try {
                    Receive(1);
                    Confirm(0,0);
                    if(!SetCursorPos(x+20,y+12))throw new InvalidOperationException("drag");
                    Receive(32);
                } finally {Send(new Input{Flags=4});}
                Receive(2);
                Confirm(20,12);
                Idle();
                Send(new Input{Flags=8},new Input{Flags=16});
                Receive(12);
                Confirm(20,12);
                Idle();
                Send(new Input{Flags=0x800,Delta=120});
                Receive(63);
                Confirm(20,12);
            } finally {DestroyWindow(below);}
        }
        static void Owned(int pid,IntPtr hwnd) {
            if(hwnd==IntPtr.Zero || GetWindowThreadProcessId(hwnd,out var id)==0 || pid!=id)
                throw new InvalidOperationException("unowned window");
        }
        static void Idle() {
            foreach (int key in new[] {1,2,4,16,17,18,91,92}) {
                if (GetAsyncKeyState(key)<0) throw new InvalidOperationException("operator input active");
            }
        }
        static void Send(params Input[] input) {
            if(SendInput((uint)input.Length,input,Marshal.SizeOf<Input>())!=input.Length)
                throw new InvalidOperationException("input incomplete");
        }
        public static bool Passive(int pid,IntPtr hwnd) {
            Owned(pid,hwnd);
            int style=GetWindowLongW(hwnd,-20);
            if ((style&0x80)==0 || (style&0x40000)!=0) throw new InvalidOperationException("pin role");
            return (style&0x08000000)!=0;
        }
        public static bool Editor(int pid,IntPtr hwnd) {
            Owned(pid,hwnd);
            int style=GetWindowLongW(hwnd,-20);
            return (style&0x40000)!=0 && (style&0x08000080)==0;
        }
        static void Verify(int pid, IntPtr pin,IntPtr source) {
            Owned(Environment.ProcessId,source);
            if(GetForegroundWindow()!=source || !Passive(pid,pin))
                throw new InvalidOperationException("focus or activation changed");
        }
        // The dedicated two-display probe has its own PID. The caller checks
        // its launch handshake and controls both surfaces. Do not transfer
        // foreground to the PowerShell test helper before a capture hotkey.
        public static void RightFromProbe(int pid,IntPtr pin,int probe,IntPtr source,int x,int y) {
            RightFromFixture(pid,pin,probe,source,x,y,"Lexift Next fixture");
        }
        // Only unpin the second authenticated synthetic card, leaving the
        // primary card and the host's real z-order policy unchanged.
        // The two full-screen test cards initially cover the Shell. WGC
        // continues to sample the same visible source after the cards lose
        // their topmost flag. Do not touch the app, Explorer or other windows.
        public static void ExposeTray(System.Diagnostics.Process process,string executable,
            IntPtr[] cards,int owner,IntPtr foreground) {
            var start=process.StartInfo;
            if (process.HasExited || process.Id==owner || foreground!=GetForegroundWindow() ||
                !string.Equals(start.FileName,executable,StringComparison.OrdinalIgnoreCase) ||
                !string.Equals(process.MainModule.FileName,executable,StringComparison.OrdinalIgnoreCase) ||
                !start.RedirectStandardInput || !start.RedirectStandardOutput ||
                start.ArgumentList.Count!=1 || start.ArgumentList[0]!="--surface" ||
                cards.Length!=2 || cards[0]==cards[1])
                throw new InvalidOperationException("invalid live source");
            Owned(owner,foreground);
            foreach(var card in cards) Owned(process.Id,card);
            foreach(var card in cards) {
                if (process.HasExited || foreground!=GetForegroundWindow() || !IsWindowVisible(card))
                    throw new InvalidOperationException("invalid live source");
                Owned(process.Id,card);
                if(!SetWindowPos(card,new IntPtr(1),0,0,0,0,0x213))
                    throw new InvalidOperationException("unavailable notification area");
                if(Topmost(process.Id,card) || foreground!=GetForegroundWindow())
                    throw new InvalidOperationException("live source changed");
            }
            Owned(owner,foreground);
        }
        public static void LowerOtherCard(System.Diagnostics.Process process,string executable,IntPtr active,IntPtr other) {
            if(process.HasExited || !String.Equals(process.MainModule.FileName,executable,StringComparison.OrdinalIgnoreCase) ||
                !process.StartInfo.RedirectStandardInput || !process.StartInfo.RedirectStandardOutput ||
                process.StartInfo.ArgumentList.Count!=1 || process.StartInfo.ArgumentList[0]!="--ocr-source" ||
                other==active || active!=GetForegroundWindow() ||
                !Topmost(process.Id,active) || !Topmost(process.Id,other) || !IsWindowVisible(other) ||
                !SetWindowPos(other,new IntPtr(-2),0,0,0,0,0x13) || Topmost(process.Id,other) ||
                active!=GetForegroundWindow()) throw new InvalidOperationException("unexpected annotation fixture");
        }
        public static void RightFromCard(int pid,IntPtr pin,System.Diagnostics.Process process,IntPtr source,int x,int y) {
            var start=process.StartInfo;
            if(process.HasExited || !start.RedirectStandardInput || !start.RedirectStandardOutput ||
                !String.Equals(System.IO.Path.GetFileName(start.FileName),"freeze.exe",StringComparison.OrdinalIgnoreCase) ||
                start.ArgumentList.Count!=1 || start.ArgumentList[0]!="--ocr-source")
                throw new InvalidOperationException("unexpected annotation fixture");
            RightFromFixture(pid,pin,process.Id,source,x,y,"Lexift Next");
        }
        static void RightFromFixture(int pid,IntPtr pin,int probe,IntPtr source,int x,int y,string requiredTitle) {
            void Check() {
                Idle();
                Owned(probe,source);
                var title=new System.Text.StringBuilder(64);
                var type=new System.Text.StringBuilder(32);
                if(pid==probe || !IsWindowVisible(source) || source!=GetForegroundWindow() ||
                    !Topmost(probe,source) || GetWindowTextW(source,title,title.Capacity)==0 ||
                    title.ToString()!=requiredTitle ||
                    GetClassNameW(source,type,type.Capacity)==0 ||
                    !String.Equals(type.ToString(),"STATIC",StringComparison.OrdinalIgnoreCase) ||
                    !Passive(pid,pin) || !IsWindowVisible(pin))
                    throw new InvalidOperationException("focus or activation changed");
            }
            Check();
            if(!SetCursorPos(x,y))throw new InvalidOperationException("pointer");
            Thread.Sleep(75);
            Check();
            if(!GetCursorPos(out var at) || at.X!=x || at.Y!=y || WindowFromPoint(at)!=pin)
                throw new InvalidOperationException("pin occluded");
            Send(new Input{Flags=8},new Input{Flags=16});
        }
        public static string HitOwner(int app,int fixture,IntPtr pin,int x,int y){
            Owned(app,pin);
            IntPtr hit=WindowFromPoint(new Point{X=x,Y=y});
            GetWindowThreadProcessId(hit,out var id);
            return hit==pin?"pin":id==fixture?"fixture":id==app?"app":"other";
        }
        [StructLayout(LayoutKind.Explicit,Size=72)] struct InputThread {
            [FieldOffset(0)] public int Size;
            [FieldOffset(4)] public uint Flags;
            [FieldOffset(8)] public IntPtr Active;
            [FieldOffset(24)] public IntPtr Capture;
            [FieldOffset(32)] public IntPtr MenuOwner;
        }
        [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread,ref InputThread info);
        [DllImport("user32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)]
        static extern int GetClassNameW(IntPtr hwnd,System.Text.StringBuilder name,int size);
        public static IntPtr TextMenu(int pid, IntPtr owner) {
            Owned(pid,owner);
            if(owner!=GetForegroundWindow())throw new InvalidOperationException("text selection owner lost");
            uint thread=GetWindowThreadProcessId(owner,out uint id);
            var info=new InputThread{Size=Marshal.SizeOf<InputThread>()};
            if(thread==0||id!=pid||!GetGUIThreadInfo(thread,ref info))
                throw new InvalidOperationException("text menu owner unavailable");
            if(info.MenuOwner!=IntPtr.Zero&&info.MenuOwner!=owner)
                throw new InvalidOperationException("text menu owner changed");
            if(info.Active!=owner || (info.Flags&0x14)==0)return IntPtr.Zero;
            IntPtr result=IntPtr.Zero;
            bool unique=EnumWindows((window,data)=>{
                if(GetWindowThreadProcessId(window,out uint app)!=thread||app!=pid||!IsWindowVisible(window))return true;
                var kind=new System.Text.StringBuilder(32);
                if(GetClassNameW(window,kind,kind.Capacity)==0||kind.ToString()!="#32768")return true;
                if(result!=IntPtr.Zero)return false;
                result=window;
                return true;
            },IntPtr.Zero);
            if(!unique)throw new InvalidOperationException("ambiguous native text menu");
            return result;
        }
        // TrackPopupMenuEx creates a separate system menu on the editor's
        // thread. A provider may expose it as an independent UIA root.
        [StructLayout(LayoutKind.Sequential)] struct MenuBar {
            public int Size, Left, Top, Right, Bottom;
            public IntPtr Handle, Window;
            public int State;
        }
        [DllImport("user32.dll")] static extern bool GetMenuBarInfo(IntPtr window,int obj,int item,ref MenuBar info);
        [DllImport("user32.dll")] static extern int GetMenuItemCount(IntPtr menu);
        [DllImport("user32.dll")] static extern uint GetMenuState(IntPtr menu,uint pos,uint flags);
        [DllImport("user32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)]
        static extern int GetMenuStringW(IntPtr menu,uint pos,System.Text.StringBuilder label,int limit,uint flags);
        public static bool VerifyTextMenu(int pid,IntPtr owner,IntPtr popup,bool chinese) {
            if(popup==IntPtr.Zero || TextMenu(pid,owner)!=popup)return false;
            var info=new MenuBar{Size=Marshal.SizeOf<MenuBar>()};
            if(!GetMenuBarInfo(popup,-4,0,ref info)||info.Handle==IntPtr.Zero||
               GetMenuItemCount(info.Handle)!=3)return false;
            foreach(uint pos in new uint[]{0,2}) {
                var label=new System.Text.StringBuilder(32);
                string expected=pos==0?(chinese?"复制":"Copy"):(chinese?"全选":"Select all");
                if((GetMenuState(info.Handle,pos,1024)&3)!=0 ||
                    GetMenuStringW(info.Handle,pos,label,label.Capacity,1024)==0 ||
                    label.ToString()!=expected)return false;
            }
            return TextMenu(pid,owner)==popup;
        }
        public static void Across(int pid,IntPtr pin,IntPtr source,int x,int y,int toX,int toY) {
            Verify(pid,pin,source);
            if(!SetCursorPos(x,y))throw new InvalidOperationException("test pointer");
            Thread.Sleep(72);
            Verify(pid,pin,source);
            Idle();
            if(!GetCursorPos(out var start) || start.X!=x || start.Y!=y || WindowFromPoint(start)!=pin)
                throw new InvalidOperationException("pin origin unavailable");
            uint thread=GetWindowThreadProcessId(pin,out var process);
            if(thread==0 || process!=pid) throw new InvalidOperationException("unowned capture");
            var info=new InputThread {Size=Marshal.SizeOf<InputThread>()};
            int steps=Math.Max(1,(Math.Max(Math.Abs(toX-x),Math.Abs(toY-y))+17)/18);
            if(steps>500)throw new InvalidOperationException("unexpected desktop layout");
            Send(new Input{Flags=2});
            try {
                Thread.Sleep(80);
                for(int n=1;n<=steps;n++){
                    Verify(pid,pin,source);
                    if(!GetGUIThreadInfo(thread,ref info) || info.Capture!=pin)
                        throw new InvalidOperationException("pin capture lost");
                    if(!SetCursorPos(x+(toX-x)*n/steps,y+(toY-y)*n/steps))
                        throw new InvalidOperationException("pin movement failed");
                    Thread.Sleep(18);
                }
                Thread.Sleep(130);
                Verify(pid,pin,source);
            } finally { Send(new Input{Flags=4}); }
            Thread.Sleep(140);
            if(GetGUIThreadInfo(thread,ref info) && info.Capture==pin)
                throw new InvalidOperationException("mouse stayed captured");
            Verify(pid,pin,source);
        }
        public static void Pointer(int pid,IntPtr pin,IntPtr source,int x,int y,string operation) {
            Verify(pid,pin,source);
            if(!SetCursorPos(x,y)) throw new InvalidOperationException("cursor unavailable");
            Thread.Sleep(55);
            Idle();
            Verify(pid,pin,source);
            if(!GetCursorPos(out var at) || at.X!=x || at.Y!=y || WindowFromPoint(at)!=pin)
                throw new InvalidOperationException("pin occluded");
            switch(operation) {
                case "right":
                    Send(new Input{Flags=8},new Input{Flags=16});
                    return;
                case "wheel":
                    Send(new Input{Flags=0x800,Delta=120});
                    break;
                case "wheel-quarter-back":
                    Send(new Input{Flags=0x800,Delta=-30});
                    break;
                case "drag":
                    Send(new Input{Flags=2});
                    try {
                        Thread.Sleep(65);
                        for(int i=1;i<=12;i++) {
                            Verify(pid,pin,source);
                            if(!SetCursorPos(x+4*i,y+3*i)) throw new InvalidOperationException("drag failed");
                            Thread.Sleep(35);
                        }
                    } finally {Send(new Input{Flags=4});}
                    break;
                default:throw new ArgumentException("operation");
            }
            Thread.Sleep(140);
            Verify(pid,pin,source);
        }
        // hash straight RGBA as decoded independently from the application's
        // PNG writer. Process one row at a time, even on the 40 MP fixture.
        public static string RgbaHash(IntPtr start,int stride,int width,int height) {
            if(start==IntPtr.Zero || width<=0 || height<=0 || (long)width*height>40000000 ||
                Math.Abs(stride)!=width*4)throw new InvalidOperationException("invalid readback bounds");
            using(var hash=System.Security.Cryptography.IncrementalHash.CreateHash(
                       System.Security.Cryptography.HashAlgorithmName.SHA256)){
                byte[] row=new byte[width*4];
                for(int y=0;y<height;y++){
                    Marshal.Copy(IntPtr.Add(start,checked(stride*y)),row,0,row.Length);
                    for(int k=0;k<row.Length;k+=4){
                        byte temp=row[k];
                        row[k]=row[k+2];
                        row[k+2]=temp;
                    }
                    hash.AppendData(row);
                }
                return Convert.ToHexString(hash.GetHashAndReset());
            }
        }
        public static int ExifDifference(IntPtr raw,int sourceStride,IntPtr image,int stride,int tag) {
            const int width=320, height=192;
            int cols=tag<5?width:height, rows=tag<5?height:width;
            if(tag<1 || tag>8 || raw==IntPtr.Zero || image==IntPtr.Zero ||
                Math.Abs(sourceStride)!=width*4 || Math.Abs(stride)!=cols*4)
                throw new InvalidOperationException("invalid EXIF readback");
            var source=new byte[width*height*4];
            for(int y=0;y<height;y++)Marshal.Copy(IntPtr.Add(raw,y*sourceStride),source,y*width*4,width*4);
            int worst=0;
            var line=new byte[cols*4];
            for(int y=0;y<rows;y++){
                Marshal.Copy(IntPtr.Add(image,y*stride),line,0,line.Length);
                for(int x=0;x<cols;x++){
                    int u=tag<5?x:y, v=tag<5?y:x;
                    if(tag==2 || tag==3 || tag==7 || tag==8)u=width-u-1;
                    if(tag==3 || tag==4 || tag==6 || tag==7)v=height-v-1;
                    int src=4*(width*v+u);
                    if(line[x*4+3]!=255)throw new InvalidOperationException("non-opaque JPEG result");
                    for(int i=0;i<3;i++)worst=Math.Max(worst,Math.Abs(source[src+i]-line[x*4+i]));
                }
            }
            return worst;
        }
        // Independently verify the four-channel numbered document and the
        // surrounding uniform source. The OS draws one child group; skip
        // only its known rectangle and report the exact verified count.
        public static int Document(IntPtr start,int stride,int width,int height,int left,int top,bool blue) {
            return NumberedDocument(start,stride,width,height,left,top,blue,249);
        }
        public static int NumberedDocument(IntPtr start,int stride,int width,int height,int left,int top,bool blue,int offset) {
            if(start==IntPtr.Zero||width<450||height<380||(long)width*height>4000000||
               Math.Abs(stride)!=width*4||left<0||left>600||top<0||top>340||
               left+width<1050||top+height<720||offset<0||offset>4096)throw new InvalidOperationException("invalid readback bounds");
            var row=new byte[width*4];
            int verified=0;
            for(int y=0;y<height;y++){
                Marshal.Copy(IntPtr.Add(start,checked(y*stride)),row,0,row.Length);
                int v=top+y-340;
                int line=v<24 ? 61440+v : v>=364 ? 40960+v-364 : offset+v-24;
                for(int x=0;x<width;x++){
                    int i=x*4, u=left+x-600;
                    if(u>=0&&u<450&&v>=0&&v<380) {
                        if(row[i]!=(line>>8)||row[i+1]!=(line&255)||row[i+2]!=(((line*67)^(u*113))&255)||row[i+3]!=255)
                            throw new InvalidOperationException("frozen document mismatch");
                    } else {
                        if(left+x>=44&&left+x<544&&top+y>=52&&top+y<302)continue;
                        if(row[i]!=(blue?95:110)||row[i+1]!=(blue?72:65)||row[i+2]!=(blue?41:85)||row[i+3]!=255)
                            throw new InvalidOperationException("window background mismatch");
                    }
                    ++verified;
                }
            }
            return verified;
        }
        public static void SaveAs(int pid,IntPtr hwnd) {
            Idle(); Owned(pid,hwnd);
            if(hwnd!=GetForegroundWindow() || !Editor(pid,hwnd)) throw new InvalidOperationException("editor lost focus");
            SendSaveAs();
        }
        public static void SavePinAs(int pid,IntPtr hwnd) {
            Idle(); Owned(pid,hwnd);
            if(hwnd!=GetForegroundWindow() || Passive(pid,hwnd)) throw new InvalidOperationException("active pin lost focus");
            SendSaveAs();
        }
        static void SendSaveAs() {
            Send(new Input{Type=1,Key=17},new Input{Type=1,Key=16},new Input{Type=1,Key=83},
                new Input{Type=1,Key=83,Up=2},new Input{Type=1,Key=16,Up=2},new Input{Type=1,Key=17,Up=2});
        }
    }
}
