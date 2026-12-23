using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
namespace Lexift.Recording {
  // No desktop DC and no global input, audio device, screenshot or hook.
  public static class Surface {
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
    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleBitmap(IntPtr dc,int width,int height);
    [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc,IntPtr obj);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr obj);
    [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
    [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr dc,int x,int y,int w,int h,IntPtr source,int sx,int sy,uint op);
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
    static Dictionary<IntPtr,int> modes=new Dictionary<IntPtr,int>();
    static long frequency;
    static volatile bool quit;
    static bool interactive;
    static bool micro;
    static bool fineLines;
    static bool dense;
    static IntPtr pointerCard;
    static int downs, ups, drags, wheels, escapes;
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Rect r);
    // A separate ordinary test window sits below the topmost recording
    // surface. It only counts messages it receives, never global input.
    static IntPtr PointerTarget(IntPtr card,bool close){
      if(close){
        if(pointerCard==IntPtr.Zero)return IntPtr.Zero;
        int result=(downs==2&&ups==2?1:0)|(drags>0?2:0)|(wheels==1?4:0)|(escapes==1?8:0);
        if(!DestroyWindow(pointerCard))return IntPtr.Zero;
        pointerCard=IntPtr.Zero;
        return (IntPtr)result;
      }
      if(pointerCard!=IntPtr.Zero||!GetWindowRect(card,out var bounds))return IntPtr.Zero;
      downs=ups=drags=wheels=escapes=0;
      pointerCard=CreateWindowExW(0x80,"LexiftNextRecorderInput","Lexift input test",0x80000000,
          bounds.l+64,bounds.t+64,480,224,IntPtr.Zero,IntPtr.Zero,GetModuleHandleW(IntPtr.Zero),IntPtr.Zero);
      if(pointerCard==IntPtr.Zero||!SetWindowPos(pointerCard,IntPtr.Zero,0,0,0,0,0x0053))return IntPtr.Zero;
      return pointerCard;
    }
    static long Time() {QueryPerformanceCounter(out var q);return (long)(q*(10000000.0/frequency));}
    static void Block(IntPtr dc,Rect r,uint color){
      SetDCBrushColor(dc,color);FillRect(dc,ref r,GetStockObject(18));
    }
    static void ResolutionChart(IntPtr dc){
      // Original 640 x 360 selection at (8,4). The outer two pixels and
      // the next two pixels must remain separate on all four sides.
      for(int i=0;i<=2;i+=2){
        int left=8+i,right=648-i,top=4+i,bottom=364-i;
        uint fill=i==0?0x00FFFFFFu:0u;
        Block(dc,new Rect{l=left,t=top,r=right,b=top+2},fill);
        Block(dc,new Rect{l=left,t=bottom-2,r=right,b=bottom},fill);
        Block(dc,new Rect{l=left,t=top,r=left+2,b=bottom},fill);
        Block(dc,new Rect{l=right-2,t=top,r=right,b=bottom},fill);
      }
      for(int x=136;x<216;x++)
        Block(dc,new Rect{l=x,t=248,r=x+1,b=296},x%2==0?0x00FFFFFFu:0u);
      for(int y=248;y<296;y++)
        Block(dc,new Rect{l=420,t=y,r=500,b=y+1},y%2==0?0x00FFFFFFu:0u);
    }
    static void Mark(IntPtr h,bool full){
      var r=new Rect{l=0,t=0,r=620,b=interactive?244:180};
      if(dense){r.r=1920;r.b=1024;}
      if(full) GetClientRect(h,out r);
      InvalidateRect(h,ref r,false); UpdateWindow(h);
    }
    // Keep each center free of the moving stripes. An independent decoder
    // checks all 200 centers against the same frame's 18-bit source ID.
    static void MovingField(IntPtr dc,long identity){
      for(int index=0;index<200;index++){
        int x=index%20*96,y=224+index/20*80;
        uint mix=unchecked((uint)identity*374761393u+(uint)index*668265263u);
        mix=unchecked((mix^(mix>>13))*1274126177u);
        mix^=mix>>16;
        uint grey=38+60*(mix>>30);
        Block(dc,new Rect{l=x,t=y,r=x+96,b=y+80},grey*0x010101u);
        int u=(int)((identity*7+index*3)%66);
        uint accent=(mix&0x00000010)==0?0x0030C0F0u:0x00EA6430u;
        Block(dc,new Rect{l=x+u,t=y+6,r=x+u+28,b=y+24},accent);
        Block(dc,new Rect{l=x+68-u,t=y+56,r=x+96-u,b=y+74},0x00FFFFFFu-accent);
      }
    }
    static IntPtr Handle(IntPtr h,uint msg,IntPtr wp,IntPtr lp){
      if(msg==0x8373&&interactive&&modes.ContainsKey(h))return PointerTarget(h,wp==(IntPtr)1);
      if(h==pointerCard&&pointerCard!=IntPtr.Zero){
        if(msg==0x100&&wp==(IntPtr)27)escapes++;
        if(msg==0x201)downs++;
        if(msg==0x202)ups++;
        if(msg==0x200&&((long)wp&1)!=0)drags++;
        if(msg==0x20a)wheels++;
      }
      if(msg==0x8372&&interactive&&modes.ContainsKey(h)){
        // The host's freeze fixture must be fully unobscured. Return to a
        // passive non-topmost source before WGC is allowed to begin.
        bool front=wp==(IntPtr)1;
        var keys=new List<IntPtr>(modes.Keys);
        foreach(var card in keys){
          var ex=GetWindowLongW(card,-20);
          if(SetWindowLongW(card,-20,front?ex&~0x08000000:ex|0x08000000)==0)return IntPtr.Zero;
          if(!SetWindowPos(card,(IntPtr)(front?-1:-2),0,0,0,0,0x0033))return IntPtr.Zero;
          if(!front&&!SetWindowPos(card,(IntPtr)1,0,0,0,0,0x0013))return IntPtr.Zero;
          modes[card]=wp!=(IntPtr)2&&card==h?1:0;Mark(card,true);
        }
        if(front&&!SetForegroundWindow(h))return IntPtr.Zero;
        return (IntPtr)1;
      }
      if(msg==0x8371){
        int v=(int)wp;
        if(!modes.ContainsKey(h)||v<0||v>4)return IntPtr.Zero;
        modes[h]=v; Mark(h,true);return (IntPtr)1;
      }
      if(msg==0x0010){quit=true;return IntPtr.Zero;}
      if(msg==0x0014)return (IntPtr)1;
      if(msg!=0x000F)return DefWindowProcW(h,msg,wp,lp);
      var target=BeginPaint(h,out var paint);
      GetClientRect(h,out var r);
      int width=paint.clip.r,height=paint.clip.b;
      var dc=CreateCompatibleDC(target);
      var bitmap=CreateCompatibleBitmap(target,width,height);
      var previous=SelectObject(dc,bitmap);
      Block(dc,r,0x00AA5533);
      long time=Time();
      modes.TryGetValue(h,out int mode);
      long value=mode==1?time/50000&0x3ffff:mode==2?262142:mode==3?262143:12345;
      if(mode==1&&value>=262142)value=0;
      for(int i=0;i<18;i++){
         int x=10+i*32;
         uint color=((value>>i)&1)!=0?0x00FFFFFFu:0u;
         Block(dc,new Rect{l=x,t=10,r=x+28,b=46},color);
         // The host also crops the picture centrally. A duplicate row
         // survives that edit and verifies the saved first and last frame.
         if(interactive){
           int inner=104+i*24;
           Block(dc,new Rect{l=inner,t=204,r=inner+20,b=232},color);
         }
      }
      Block(dc,new Rect{l=32,t=70,r=136,b=158},time%20000000<1800000 && mode==1 ?0x00FFFFFFu:0u);
      Block(dc,new Rect{l=160,t=70,r=264,b=158},0x000000FF);
      Block(dc,new Rect{l=288,t=70,r=392,b=158},0x0000FF00);
      Block(dc,new Rect{l=416,t=70,r=520,b=158},0x00FF0000);
      // A 12x12 monochrome copy of the same 18-bit identity. The camera
      // selects (8,4) + (320,180); two pixels remain on each side to
      // absorb UI rounding when dragging the minimum 16x16 crop.
      if(interactive && micro){
        Block(dc,new Rect{l=324,t=180,r=348,b=204},0x00808080u);
        for(int bit=0;bit<18;bit++){
          int left=330+(bit%6)*2,top=186+(bit/6)*4;
          uint bitColor=((value>>bit)&1)!=0?0x00FFFFFFu:0u;
          Block(dc,new Rect{l=left,t=top,r=left+2,b=top+4},bitColor);
        }
      }
      if(fineLines)ResolutionChart(dc);
      if(dense)MovingField(dc,value);
      if(!BitBlt(target,0,0,width,height,dc,0,0,0x00CC0020))quit=true;
      SelectObject(dc,previous);
      DeleteObject(bitmap);
      DeleteDC(dc);
      EndPaint(h,ref paint);
      GdiFlush();
      return IntPtr.Zero;
    }
    public static void Run(bool host,bool minimum,bool chart,bool moving){
      interactive=host;
      micro=host&&minimum;
      fineLines=host&&chart;
      dense=!host&&moving;
      if(SetThreadDpiAwarenessContext((IntPtr)(-4))==IntPtr.Zero)throw new Exception("dpi");
      var id=GetModuleHandleW(IntPtr.Zero);
      var cls=new Class{fn=dispatch,instance=id,name="LexiftNextRecorderFixture"};
      if(RegisterClassW(ref cls)==0||!QueryPerformanceFrequency(out frequency))throw new Exception("class");
      if(host){
        var inputClass=new Class{fn=dispatch,instance=id,name="LexiftNextRecorderInput"};
        if(RegisterClassW(ref inputClass)==0)throw new Exception("input class");
      }
      var displays=new Dictionary<uint,Rect>();
      EnumDisplayMonitors(IntPtr.Zero,IntPtr.Zero,(h,dc,r,p)=>{
          var info=new Monitor{cb=Marshal.SizeOf<Monitor>()};
          if(!GetMonitorInfoW(h,ref info)||GetDpiForMonitor(h,0,out uint x,out uint y)!=0||x!=y||displays.ContainsKey(x))return false;
          displays[x]=info.area;return true;
      },IntPtr.Zero);
      if(displays.Count!=2||!displays.ContainsKey(96)||!displays.ContainsKey(120))throw new Exception("displays");
      var timer=CreateWaitableTimerExW(IntPtr.Zero,IntPtr.Zero,2,0x1F0003);
      if(timer==IntPtr.Zero)throw new Exception("timer");
      var cards=new List<IntPtr>();
      try{
        foreach(uint dpi in new uint[]{96,120}){
          var area=displays[dpi];
          var h=CreateWindowExW(0x08000080,cls.name,"Lexift test",0x80000000,area.l,area.t,area.r-area.l,area.b-area.t,IntPtr.Zero,IntPtr.Zero,id,IntPtr.Zero);
          if(h==IntPtr.Zero)throw new Exception("create");
          modes.Add(h,0);cards.Add(h);
          if(!SetWindowPos(h,(IntPtr)1,area.l,area.t,area.r-area.l,area.b-area.t,0x0050))throw new Exception("placement");
          Mark(h,true);
        }
        if(cards.Contains(GetForegroundWindow()))throw new Exception("foreground");
        Console.WriteLine("ready "+(long)cards[0]+" "+(long)cards[1]);
        var stop=new Thread(()=>{
          try{
            while(true){
              string line=Console.ReadLine();
              if(!host||line==null||line=="quit")break;
              int index=line.EndsWith(" 96")?0:line.EndsWith(" 120")?1:-1;
              bool front=line.StartsWith("show ");
              bool idle=line.StartsWith("idle ");
              if(index<0||(!front&&!idle&&!line.StartsWith("behind ")))break;
              bool ok=SendMessageTimeoutW(cards[index],0x8372,(IntPtr)(front?1:idle?2:0),IntPtr.Zero,3,1200,out var answer)!=IntPtr.Zero&&answer==(IntPtr)1;
              Console.WriteLine(ok?"ok":"error");
            }
          } finally {quit=true;}
        }){IsBackground=true};stop.Start();
        while(!quit){
          while(PeekMessageW(out var msg,IntPtr.Zero,0,0,1))DispatchMessageW(ref msg);
          if(!host&&cards.Contains(GetForegroundWindow()))throw new Exception("foreground");
          bool animated=false;
          foreach(var h in cards)if(modes[h]==1){animated=true;Mark(h,false);}
          long due=animated?-55000:-150000;
          if(!SetWaitableTimer(timer,ref due,0,IntPtr.Zero,IntPtr.Zero,false)||WaitForSingleObject(timer,1000)!=0)throw new Exception("wait");
        }
      }finally{
        if(pointerCard!=IntPtr.Zero)DestroyWindow(pointerCard);
        foreach(var h in cards)DestroyWindow(h);
        CloseHandle(timer);
      }
    }
  }
}
