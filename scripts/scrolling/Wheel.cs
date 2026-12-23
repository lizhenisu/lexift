using System;
using System.Runtime.InteropServices;

namespace Lexift.ScrollTests {
    public static class Wheel {
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
        [DllImport("user32.dll")] private static extern IntPtr GetAncestor(IntPtr window, uint mode);
        [DllImport("user32.dll")] private static extern IntPtr SendMessageTimeoutW(
            IntPtr window, uint message, IntPtr wparam, IntPtr lparam, uint flags, uint timeout, out IntPtr result);
        [DllImport("user32.dll")] private static extern bool GetWindowDisplayAffinity(IntPtr window, out uint affinity);
        [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] private static extern IntPtr WindowFromPoint(Point point);
        [DllImport("user32.dll")] private static extern bool GetCursorPos(out Point point);
        [DllImport("user32.dll")] private static extern uint SendInput(uint count, Input[] values, int size);
        [DllImport("user32.dll")] private static extern short GetAsyncKeyState(int key);
        [StructLayout(LayoutKind.Sequential)]
        private struct Point { public int X, Y; }
        [StructLayout(LayoutKind.Explicit,Size=40)]
        private struct Input {
            [FieldOffset(0)] public uint Type;
            [FieldOffset(16)] public uint Delta;
            [FieldOffset(20)] public uint Flags;
        }

        public static int VerifyRgba(byte[] bgra,int width,int height,bool horizontal) {
            long size=(long)width*height;
            if(width<=0 || height<=0 || size>32000000 || bgra.Length!=size*4) throw new InvalidOperationException("invalid frame range");
            int span=horizontal?width:height;
            for(int y=0;y<height;y++){
                for(int x=0;x<width;x++) {
                    int pos=horizontal?x:y;
                    int across=horizontal?y:x;
                    int id= pos<24 ? 61440+pos : pos>=span-16 ? 40960+pos+16-span : pos-24;
                    int i=(y*width+x)*4;
                    if (bgra[i]!=(id>>8) || bgra[i+1]!=(id&255) || bgra[i+2]!=(((id*67)^(across*113))&255) || bgra[i+3]!=255)
                        throw new InvalidOperationException("limit frame mismatch");
                }
            }
            return (int)size;
        }
        // Independent document color function for the fixed polygon probe.
        // Check every opaque or transparent pixel exactly. On anti-aliased
        // boundaries compare premultiplied channels to one rounding unit.
        public static int[] Polygon(IntPtr start,int stride,int width,int height,bool horizontal){
            return Masked(start,stride,width,height,horizontal,false);
        }
        public static int[] Cutout(IntPtr start,int stride,int width,int height,bool horizontal){
            return Masked(start,stride,width,height,horizontal,true);
        }
        static int[] Masked(IntPtr start,int stride,int width,int height,bool horizontal,bool cutout){
            if(start==IntPtr.Zero || width!=450 || height!=380 || Math.Abs(stride)!=width*4)
                throw new InvalidOperationException("wrong polygon extent");
            int opaque=0,clear=0,fringe=0;
            int span=horizontal?width:height;
            byte[] row=new byte[width*4];
            for(int y=0;y<height;y++){
                Marshal.Copy(IntPtr.Add(start,checked(y*stride)),row,0,row.Length);
                for(int x=0;x<width;x++){
                    int i=x*4, a=row[i+3];
                    if(cutout) {
                        // The hole starts at (152,100) and spans 126 by 90.
                        // Check both sides independently of the rendered mask.
                        bool hole=x>=156 && x<274 && y>=104 && y<186;
                        bool nearHole=x>=148 && x<282 && y>=96 && y<194;
                        bool sheet=x>=4 && x<width-4 && y>=4 && y<height-4 && !nearHole;
                        if((hole && a!=0) || (sheet && a!=255))
                            throw new InvalidOperationException("cutout changed");
                    } else {
                        // The diagonal cuts off (290,0)..(450,140). Only the
                        // rounded outline itself may vary in coverage.
                        int distance=x*7-y*8-2030;
                        bool interior=x>=9 && x<width-9 && y>=9 && y<height-9 && distance < -90;
                        if((interior && a!=255) || (distance>90 && a!=0))
                            throw new InvalidOperationException("polygon mask changed");
                    }
                    if(a==0){
                        if((row[i]|row[i+1]|row[i+2])!=0)
                            throw new InvalidOperationException("nonempty transparent polygon");
                        clear++;
                        continue;
                    }
                    int pos=horizontal?x:y, other=horizontal?y:x;
                    int n=pos<24?61440+pos:pos>=span-16?40960+pos+16-span:240+pos-24;
                    int r=((n*67)^(other*113))&255,g=n&255,b=n>>8;
                    int tolerance=a==255?0:255;
                    if(Math.Abs((row[i]-b)*a)>tolerance || Math.Abs((row[i+1]-g)*a)>tolerance ||
                        Math.Abs((row[i+2]-r)*a)>tolerance)
                        throw new InvalidOperationException("polygon content changed");
                    if(a==255)opaque++;else fringe++;
                }
            }
            if(cutout){
                // The interior of the hole is 11,340 pixels. The complete
                // alpha raster is also compared byte-for-byte on replay.
                if(clear<118*82 || clear>134*98 || opaque<155000)
                    throw new InvalidOperationException("unexpected cutout coverage");
            } else if(clear<10800 || clear>11550 || opaque<159250 || fringe<120 || fringe>520)
                throw new InvalidOperationException("unexpected polygon coverage");
            return new int[]{opaque,clear,fringe};
        }
        public static void CheckCutout() {
            const int width=450,height=380,pitch=width*4,hole=126*90;
            var bytes=new byte[pitch*height];
            var lease=GCHandle.Alloc(bytes,GCHandleType.Pinned);
            try {
                foreach(bool horizontal in new[]{false,true}) {
                    Array.Clear(bytes);
                    int lines=horizontal?width:height,across=horizontal?height:width;
                    for(int n=0;n<lines;n++) {
                        int id=n<24 ? 0xf000+n : (lines-n<=16 ? 0xa010+n-lines : n+216);
                        for(int k=0;k<across;k++) {
                            int x=horizontal?n:k,y=horizontal?k:n;
                            if(x>=152 && x<278 && y>=100 && y<190)continue;
                            int at=y*pitch+x*4;
                            bytes[at]=(byte)(id/256);
                            bytes[at+1]=(byte)(id%256);
                            bytes[at+2]=(byte)((id*67%256)^(k*113%256));
                            bytes[at+3]=255;
                        }
                    }
                    var start=lease.AddrOfPinnedObject();
                    var counts=Cutout(start,pitch,width,height,horizontal);
                    if(counts[0]!=width*height-hole || counts[1]!=hole || counts[2]!=0)
                        throw new InvalidOperationException("cutout reference");
                    void Reject(int index,byte value) {
                        byte old=bytes[index];
                        bytes[index]=value;
                        try { Cutout(start,pitch,width,height,horizontal); }
                        catch(InvalidOperationException) {return;}
                        finally {bytes[index]=old;}
                        throw new InvalidOperationException("invalid cutout accepted");
                    }
                    Reject(160*pitch+200*4+3,255);
                    Reject(110*pitch+42*4,128);
                }
            } finally {lease.Free();}
        }
        private static void Verify(IntPtr handle, int id) {
            if (handle == IntPtr.Zero || GetWindowThreadProcessId(handle, out var owner) == 0 ||
                owner != id || GetAncestor(handle, 2) != handle)
                throw new InvalidOperationException("unowned test window");
        }
        private delegate bool Enumerate(IntPtr handle, IntPtr data);
        [DllImport("user32.dll")] private static extern bool EnumWindows(Enumerate callback, IntPtr data);
        [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr handle);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern int GetWindowTextW(IntPtr handle, System.Text.StringBuilder text, int n);
        public static int Visible(int id,string title,bool excluded) => CountWindows(id,title,excluded,true);
        public static int Owners(int id,string title) => CountWindows(id,title,false,false);
        static int CountWindows(int id,string title,bool excluded,bool visibleOnly) {
            int count=0;
            bool rejected=false;
            EnumWindows((handle,data)=>{
                if (GetWindowThreadProcessId(handle,out int owner) == 0 || owner != id || (visibleOnly && !IsWindowVisible(handle))) return true;
                var text=new System.Text.StringBuilder(120);
                if (GetWindowTextW(handle,text,120)>0 && text.ToString()==title) {
                    count++;
                    if(excluded && (!GetWindowDisplayAffinity(handle,out uint value) || value!=0x11)) rejected=true;
                }
                return true;
            },IntPtr.Zero);
            if(rejected) throw new InvalidOperationException("unprotected guide");
            return count;
        }
        public static void Excluded(IntPtr handle, int id) {
            Verify(handle,id);
            if (!GetWindowDisplayAffinity(handle, out var affinity) || affinity != 0x11)
                throw new InvalidOperationException("capture exclusion absent");
        }
        public static string ResumeTarget(IntPtr toolbar,int host,IntPtr source,int probe,int x,int y) {
            Verify(toolbar,host);
            Verify(source,probe);
            IntPtr hit=WindowFromPoint(new Point {X=x,Y=y});
            if(hit==toolbar)return "toolbar";
            if(hit==source)return "source";
            IntPtr root=GetAncestor(hit,2);
            if(root==source)return "source-child";
            if(root!=IntPtr.Zero && GetWindowThreadProcessId(root,out int id)!=0 && id==host)return "other-control";
            return "unconfirmed";
        }
        public static int Count(IntPtr handle, int id, bool horizontal) {
            Verify(handle,id);
            if (SendMessageTimeoutW(handle, (uint)(0x8000 + (horizontal ? 203 : 202)),
                IntPtr.Zero,IntPtr.Zero,2,250,out var result) == IntPtr.Zero)
                throw new InvalidOperationException("synthetic wheel count");
            Verify(handle,id);
            return unchecked((int)result.ToInt64()) * (horizontal ? 1 : -1);
        }
        public static void Step(IntPtr handle, int id, bool horizontal) {
            Verify(handle,id);
            foreach(int key in new int[]{1,2,4,0x10,0x11,0x12,0x5b,0x5c})
                if (GetAsyncKeyState(key) < 0) throw new InvalidOperationException("conflicting input");
            if (GetForegroundWindow() != handle || !GetCursorPos(out var p) ||
                WindowFromPoint(p) != handle) throw new InvalidOperationException("target changed");
            var step = new Input {Delta = horizontal ? 40u : unchecked((uint)-40),
                                  Flags = horizontal ? 0x1000u : 0x0800u};
            if (SendInput(1, new[]{step}, Marshal.SizeOf<Input>()) != 1)
                throw new InvalidOperationException("failed wheel event");
        }
    }
}
