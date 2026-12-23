using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
namespace Lexift.Recording {
  // No desktop DC and no global input, audio device, screenshot or hook.
  public static class EffectsCard {
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int l,t,r,b; }
    [StructLayout(LayoutKind.Sequential)]
    struct Monitor { public int cb; public Rect area,work; public uint flags; }
    [StructLayout(LayoutKind.Sequential)]
    struct Msg { public IntPtr wnd; public uint code; public IntPtr wp,lp; public uint time; public int x,y; public uint priv; }
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    struct Class { public uint style; public Callback fn; public int clsExtra,winExtra;
      public IntPtr instance,icon,cursor,background; public string menu,name; }
    [StructLayout(LayoutKind.Sequential)]
    unsafe struct Paint {public IntPtr dc; public int erase; public Rect clip;public int restore,update;public fixed byte reserved[32];}
    delegate IntPtr Callback(IntPtr h,uint m,IntPtr w,IntPtr l);
    delegate bool MonitorCallback(IntPtr h, IntPtr dc,IntPtr r,IntPtr arg);
    [DllImport("user32.dll")] static extern bool EnumDisplayMonitors(IntPtr h,IntPtr r,MonitorCallback fn,IntPtr arg);
    [DllImport("user32.dll")] static extern bool GetMonitorInfoW(IntPtr m,ref Monitor data);
    [DllImport("shcore.dll")] static extern int GetDpiForMonitor(IntPtr h,int type,out uint x,out uint y);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr window,int index);
    [DllImport("user32.dll")] static extern int SetWindowLongW(IntPtr window,int index,int bits);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h,uint msg,IntPtr first,IntPtr second,uint mode,uint msec,out IntPtr answer);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern ushort RegisterClassW(ref Class cls);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr CreateWindowExW(uint ex,string cls,string label,uint style,int x,int y,int w,int h,IntPtr parent,IntPtr menu,IntPtr instance,IntPtr data);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h,IntPtr after,int x,int y,int w,int hgt,uint flags);
    [DllImport("user32.dll")] static extern IntPtr DefWindowProcW(IntPtr h,uint m,IntPtr w,IntPtr l);
    [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr BeginPaint(IntPtr h,out Paint p);
    [DllImport("user32.dll")] static extern bool EndPaint(IntPtr h,ref Paint p);
    [DllImport("user32.dll")] static extern int FillRect(IntPtr d,ref Rect rect,IntPtr brush);
    [DllImport("gdi32.dll")] static extern uint SetDCBrushColor(IntPtr h,uint color);
    [DllImport("gdi32.dll")] static extern IntPtr GetStockObject(int index);
    [DllImport("gdi32.dll")] static extern bool GdiFlush();
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h,out Rect r);
    [DllImport("user32.dll")] static extern bool InvalidateRect(IntPtr h,ref Rect r,bool erase);
    [DllImport("user32.dll")] static extern bool UpdateWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool PeekMessageW(out Msg data,IntPtr h,uint first,uint last,uint mode);
    [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref Msg msg);
    [DllImport("kernel32.dll")] static extern IntPtr GetModuleHandleW(IntPtr n);
    [DllImport("kernel32.dll")] static extern bool QueryPerformanceCounter(out long value);
    [DllImport("kernel32.dll")] static extern bool QueryPerformanceFrequency(out long value);
    [DllImport("kernel32.dll")] static extern IntPtr CreateWaitableTimerExW(IntPtr sec,IntPtr name,uint flags,uint access);
    [DllImport("kernel32.dll")] static extern bool SetWaitableTimer(IntPtr h,ref long due,int repeat,IntPtr callback,IntPtr arg,bool resume);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr h,uint timeout);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);

    static Callback dispatch=Handle;
    [StructLayout(LayoutKind.Sequential)]
    struct Bitmap { public int size,width,height; public ushort planes,bits;
      public uint compression,image; public int x,y; public uint used,important; }
    [DllImport("gdi32.dll")] static extern int SetDIBitsToDevice(IntPtr dc,int x,int y,
      uint w,uint h,int sx,int sy,uint start,uint lines,[In] uint[] pixels,ref Bitmap info,uint usage);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);

    // This class is used only by host.ps1 -DynamicInk. Leave the historical
    // Surface.cs fixture unchanged for source-hash comparisons.
    static readonly List<IntPtr> cards=new List<IntPtr>(2);
    static readonly string[] commands={"show","behind","mask-open","mask-ready","lens-open","lens-ready","tail"};
    static readonly uint[][] planes={Make(0),Make(1),Make(2)};
    static long frequency;
    static volatile bool quit;
    static bool failed;
    static int state=-1;
    static IntPtr active;
    const uint White=0xffffffff,Black=0xff000000;
    static uint Gray(int n)=>0xff000000u|(uint)n*0x10101u;
    static void Fill(uint[] pixels,int x,int y,int width,int height,uint color){
      for(int row=y;row<y+height;row++)Array.Fill(pixels,color,row*640+x,width);
    }
    static uint[] Make(int phase){
      var p=new uint[640*360];
      Array.Fill(p,0xff3355aau);
      Fill(p,152,66,104,88,0xffff0000u);
      Fill(p,280,66,104,88,0xff00ff00u);
      Fill(p,408,66,104,88,0xff0000ffu);
      int mean=phase==0?64:phase==1?192:128;
      // The unfiltered witness at x=210 remains outside the privacy mask.
      for(int y=228;y<356;y+=4)for(int x=8;x<240;x+=4)
        Fill(p,x,y,4,4,Gray(mean+(((x^y)&4)==0?56:-56)));
      int a=phase==0?32:phase==1?224:128;
      int b=phase==0?144:phase==1?112:24;
      for(int i=0;i<4;i++)Fill(p,296+i*24,256,24,48,Gray(i%2==0?a:b));
      Fill(p,584,66,44,28,Gray(mean));
      return p;
    }
    static uint[] Frame(int stage){
      QueryPerformanceCounter(out long now);
      long time=(long)(now*(10000000.0/frequency));
      int value=(int)(time/50000&0x3ffff);
      if(value>=262142)value=0;
      var p=planes[stage==5?2:((value>>5)&1)];
      for(int bit=0;bit<18;bit++){
        uint color=(value&(1<<bit))!=0?White:Black;
        Fill(p,2+bit*32,6,28,36,color);
        Fill(p,96+bit*24,200,20,28,color);
      }
      Fill(p,24,66,104,88,time%20000000<1800000?White:Black);
      Fill(p,584,108,44,36,Gray(20+42*stage));
      return p;
    }
    static bool Owned(IntPtr h) => h!=IntPtr.Zero && GetWindowThreadProcessId(h,out uint pid)!=0
        && pid==Environment.ProcessId;
    static bool Mark(IntPtr h,bool full){
      if(!Owned(h))return false;
      var r=new Rect{l=8,t=4,r=648,b=364};
      if(full&&!GetClientRect(h,out r))return false;
      return InvalidateRect(h,ref r,false)&&UpdateWindow(h);
    }
    static IntPtr Handle(IntPtr h,uint message,IntPtr wp,IntPtr lp){
      if(message==0x8372){
        int command=(int)wp;
        if(!cards.Contains(h)||!Owned(h)||command!=state+1||command>=commands.Length||
            (command!=0 && h!=active))return IntPtr.Zero;
        active=h;
        state=command;
        if(command<2){
          bool front=command==0;
          foreach(var card in cards){
            if(!Owned(card))return IntPtr.Zero;
            int style=GetWindowLongW(card,-20);
            int requested=front?style&~0x08000000:style|0x08000000;
            if(SetWindowLongW(card,-20,requested)==0||
                !SetWindowPos(card,(IntPtr)(front?-1:-2),0,0,0,0,0x0033)||
                (!front&&!SetWindowPos(card,(IntPtr)1,0,0,0,0,0x0013))||
                !Mark(card,true))return IntPtr.Zero;
          }
          if(front&&!SetForegroundWindow(h))return IntPtr.Zero;
        }
        if(!Mark(h,false)||failed)return IntPtr.Zero;
        return (IntPtr)1;
      }
      if(message==0x10){quit=true;return IntPtr.Zero;}
      if(message==0x14)return (IntPtr)1;
      if(message!=0xf)return DefWindowProcW(h,message,wp,lp);
      var dc=BeginPaint(h,out var paint);
      try{
        if(dc==IntPtr.Zero){failed=true;return IntPtr.Zero;}
        if(paint.clip.l<8||paint.clip.t<4||paint.clip.r>648||paint.clip.b>364){
          SetDCBrushColor(dc,0xaa5533);
          FillRect(dc,ref paint.clip,GetStockObject(18));
        }
        var b=new Bitmap{size=Marshal.SizeOf<Bitmap>(),width=640,height=-360,planes=1,bits=32};
        var pixels=Frame(h==active?Math.Max(0,state-1):0);
        if(paint.clip.r>8 && paint.clip.l<648 && paint.clip.b>4 && paint.clip.t<364 &&
            SetDIBitsToDevice(dc,8,4,640,360,0,0,0,360,pixels,ref b,0)==0)failed=true;
      }finally{
        EndPaint(h,ref paint);
        if(!GdiFlush())failed=true;
      }
      return IntPtr.Zero;
    }
    static void Listen(){
      try{
        while(!quit){
          string line=Console.ReadLine();
          if(line==null||line=="quit")return;
          if(line.Length>24)return;
          var fields=line.Split(' ');
          if(fields.Length!=2)return;
          int step=Array.IndexOf(commands,fields[0]);
          int slot=fields[1]=="96"?0:fields[1]=="120"?1:-1;
          if(step<0||slot<0||!Owned(cards[slot]))return;
          bool ok=SendMessageTimeoutW(cards[slot],0x8372,(IntPtr)step,IntPtr.Zero,3,1200,out var reply)!=IntPtr.Zero
              &&reply==(IntPtr)1;
          Console.WriteLine(ok?"ok":"error");
          if(!ok)return;
        }
      }finally{quit=true;}
    }
    public static void Run(){
      if(Environment.GetEnvironmentVariable("LEXIFT_RECORDING_FIXTURE")!="controlled"||
          !Console.IsInputRedirected||!Console.IsOutputRedirected||
          SetThreadDpiAwarenessContext((IntPtr)(-4))==IntPtr.Zero)throw new InvalidOperationException("guard");
      var module=GetModuleHandleW(IntPtr.Zero);
      var cls=new Class{fn=dispatch,instance=module,name="LexiftNextRecorderFixture"};
      if(RegisterClassW(ref cls)==0||!QueryPerformanceFrequency(out frequency))throw new Exception("class");
      var displays=new Dictionary<uint,Rect>();
      bool queried=EnumDisplayMonitors(IntPtr.Zero,IntPtr.Zero,(h,dc,r,p)=>{
        var info=new Monitor{cb=Marshal.SizeOf<Monitor>()};
        if(!GetMonitorInfoW(h,ref info)||GetDpiForMonitor(h,0,out uint x,out uint y)!=0||
            x!=y||displays.ContainsKey(x)||info.area.r-info.area.l<648||info.area.b-info.area.t<364)return false;
        displays[x]=info.area;return true;
      },IntPtr.Zero);
      if(!queried||displays.Count!=2||!displays.ContainsKey(96)||!displays.ContainsKey(120))
          throw new Exception("displays");
      var timer=CreateWaitableTimerExW(IntPtr.Zero,IntPtr.Zero,2,0x1F0003);
      if(timer==IntPtr.Zero)throw new Exception("timer");
      try{
        foreach(uint dpi in new uint[]{96,120}){
          var area=displays[dpi];
          var h=CreateWindowExW(0x08000080,cls.name,"Lexift test",0x80000000,
              area.l,area.t,area.r-area.l,area.b-area.t,IntPtr.Zero,IntPtr.Zero,module,IntPtr.Zero);
          if(!Owned(h))throw new Exception("create");
          cards.Add(h);
          if(!SetWindowPos(h,(IntPtr)1,area.l,area.t,area.r-area.l,area.b-area.t,0x0050)||!Mark(h,true))
              throw new Exception("placement");
        }
        if(failed||cards.Contains(GetForegroundWindow()))throw new Exception("painting");
        Console.WriteLine("ready "+(long)cards[0]+" "+(long)cards[1]);
        var listener=new Thread(Listen){IsBackground=true};
        listener.Start();
        while(!quit){
          while(PeekMessageW(out var msg,IntPtr.Zero,0,0,1))DispatchMessageW(ref msg);
          if(failed||(state>=0&&!Mark(active,false)))throw new Exception("card unavailable");
          long due=state>=0?-55000:-150000;
          if(!SetWaitableTimer(timer,ref due,0,IntPtr.Zero,IntPtr.Zero,false)||
              WaitForSingleObject(timer,1000)!=0)throw new Exception("wait");
        }
      }finally{
        foreach(var h in cards)if(Owned(h))DestroyWindow(h);
        CloseHandle(timer);
      }
    }
  }
}
