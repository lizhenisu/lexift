using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;

namespace Lexift.Recording {
  public static class Host {
    [DllImport("user32.dll")] public static extern uint GetDoubleClickTime();
    [StructLayout(LayoutKind.Explicit,Size=40)]
    struct Input {
      [FieldOffset(0)] public uint type;
      [FieldOffset(8)] public ushort key;
      [FieldOffset(12)] public uint flags;
    }
    delegate bool Visitor(IntPtr hwnd, IntPtr state);
    [DllImport("user32.dll")] static extern bool EnumWindows(Visitor fn,IntPtr state);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr hwnd);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h,uint command);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr hwnd,StringBuilder label,int count);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr hwnd,StringBuilder label,int count);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] static extern uint SendInput(uint count, Input[] list,int length);
    [DllImport("user32.dll")] static extern bool GetWindowDisplayAffinity(IntPtr h,out uint affinity);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h,Visitor fn,IntPtr state);
    public static bool FormatOpen(int app,IntPtr h,IntPtr control) {
      var list=Formats(app,h);
      return list.Length==1&&list[0]==control&&SendMessageTimeoutW(control,0x157,IntPtr.Zero,IntPtr.Zero,3,250,out var open)!=IntPtr.Zero&&open!=IntPtr.Zero;
    }
    public static int FormatIndex(int app,IntPtr h,IntPtr control) {
      var list=Formats(app,h);
      if(list.Length!=1||list[0]!=control)throw new InvalidOperationException("ambiguous test format");
      if(SendMessageTimeoutW(control,0x147,IntPtr.Zero,IntPtr.Zero,3,250,out var selection)==IntPtr.Zero)
        throw new InvalidOperationException("format query failed");
      return (int)selection;
    }
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeoutW(IntPtr h,uint msg,IntPtr wp,IntPtr lp,uint flags,uint timeout,out IntPtr result);
    public static IntPtr Pointer(int pid, IntPtr h, bool done) {
      var name=new StringBuilder(64);
      if(GetWindowThreadProcessId(h,out uint owner)==0||owner!=pid||
         GetClassNameW(h,name,64)==0||name.ToString()!="LexiftNextRecorderFixture"||
         SendMessageTimeoutW(h,0x8373,(IntPtr)(done?1:0),IntPtr.Zero,3,1500,out var reply)==IntPtr.Zero)
          throw new InvalidOperationException("expected control card");
      if(done)return reply;
      if(GetWindowThreadProcessId(reply,out uint who)==0||who!=pid||!IsWindowVisible(reply)||
         GetClassNameW(reply,name,64)==0||name.ToString()!="LexiftNextRecorderInput")
          throw new InvalidOperationException("invalid input fixture");
      return reply;
    }
    public static long Affinity(int app, IntPtr h) {
      if(GetWindowThreadProcessId(h,out uint who)==0||who!=app) throw new InvalidOperationException("foreign HWND");
      return GetWindowDisplayAffinity(h,out uint value) ? (long)value : -1L;
    }
    public static IntPtr[] Formats(int app, IntPtr h) {
      if(GetWindowThreadProcessId(h,out uint who)==0||who!=app||h!=GetForegroundWindow())throw new InvalidOperationException("foreign dialog");
      var result=new List<IntPtr>();
      EnumChildWindows(h,(control,unused)=>{
        if(GetWindowThreadProcessId(control,out uint child)==0||child!=app||!IsWindowVisible(control))return true;
        var name=new StringBuilder(64);
        GetClassNameW(control,name,64);
        if(name.ToString()=="ComboBox"&&SendMessageTimeoutW(control,0x146,IntPtr.Zero,IntPtr.Zero,3,250,out var n)!=IntPtr.Zero&&n==(IntPtr)2)
          result.Add(control);
        return true;
      },IntPtr.Zero);
      return result.ToArray();
    }
    public static IntPtr[] Windows(int pid,string title) {
      var answer=new List<IntPtr>();
      EnumWindows((h,_)=>{
        if(GetWindowThreadProcessId(h,out uint who)==0||who!=pid||!IsWindowVisible(h)||IsIconic(h))return true;
        var name=new StringBuilder(96);
        GetWindowTextW(h,name,96);
        if(name.ToString()==title)answer.Add(h);
        return true;
      },IntPtr.Zero);
      return answer.ToArray();
    }
    // The shell helper must own the modal window, have exactly our parent's
    // image and be directly owned by the synthetic app's preview HWND.
    public static int Dialog(int app,IntPtr owner,string title) {
      return OwnedDialog(app,owner,GetForegroundWindow(),title);
    }
    public static int OwnedDialog(int app,IntPtr owner,IntPtr h,string title) {
      if(h==IntPtr.Zero||GetWindow(h,4)!=owner||!IsWindowVisible(h))return 0;
      if(GetWindowThreadProcessId(owner,out uint ourPid)==0||ourPid!=app)return 0;
      if(GetWindowThreadProcessId(h,out uint childPid)==0||childPid==0||childPid==ourPid)return 0;
      using(var parent=Process.GetProcessById(app))
      using(var child=Process.GetProcessById((int)childPid)){
        if(!String.Equals(parent.MainModule.FileName,child.MainModule.FileName,StringComparison.OrdinalIgnoreCase))return 0;
      }
      var name=new StringBuilder(96);
      GetClassNameW(h,name,96);
      if(name.ToString()!="#32770")return 0;
      GetWindowTextW(h,name,96);
      return name.ToString()==title ? (int)childPid : 0;
    }
    [StructLayout(LayoutKind.Sequential)] struct Point { public int x,y; }
    [StructLayout(LayoutKind.Sequential)] struct GuiThread {
      public uint cbSize,flags;
      public IntPtr active,focus,capture,menu,move,caret;
      public int left,top,right,bottom;
    }
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread,ref GuiThread state);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool IsChild(IntPtr owner,IntPtr child);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]
    static extern IntPtr SendMessageTimeoutW(IntPtr h,uint msg,IntPtr wp,StringBuilder lp,uint flags,uint timeout,out IntPtr result);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)]
    static extern IntPtr SendMessageTimeoutW(IntPtr h,uint msg,IntPtr wp,string lp,uint flags,uint timeout,out IntPtr result);
    // Modern Shell builds can expose only Pane nodes below FileNameControlHost.
    // Accept the focused Edit in our own modal worker and only its generated name.
    static IntPtr FocusedName(int app,IntPtr preview,int worker,IntPtr dialog,string title) {
      var thread=GetWindowThreadProcessId(dialog,out var pid);
      var state=new GuiThread{cbSize=(uint)Marshal.SizeOf<GuiThread>()};
      var name=new StringBuilder(64);
      if(thread==0||pid!=worker||worker==app||GetForegroundWindow()!=dialog||
         Dialog(app,preview,title)!=worker||!GetGUIThreadInfo(thread,ref state)||
         state.active!=dialog||!IsChild(dialog,state.focus)||
         GetWindowThreadProcessId(state.focus,out pid)!=thread||pid!=worker||
         !IsWindowEnabled(state.focus)||!IsWindowVisible(state.focus)||
         GetClassNameW(state.focus,name,name.Capacity)==0||
         !String.Equals(name.ToString(),"Edit",StringComparison.OrdinalIgnoreCase))
        throw new InvalidOperationException("test filename field not focused");
      return state.focus;
    }
    static string ReadName(IntPtr edit) {
      var value=new StringBuilder(160);
      if(SendMessageTimeoutW(edit,13 /* WM_GETTEXT */,(IntPtr)value.Capacity,value,3,350,out var count)==IntPtr.Zero||
         count.ToInt64()!=value.Length||value.Length>=value.Capacity-1)
        throw new InvalidOperationException("test filename unavailable");
      return value.ToString();
    }
    public static void FixtureName(int app,IntPtr preview,int worker,IntPtr dialog,string title,string generated) {
      var expected=new StringBuilder("界面 测试 ");
      for(int i=0;i<18;i++)expected.Append("示例录制片段");
      if(generated!=expected.Append(".Mp4").ToString()&&generated!="Lexift Next.GiF")
        throw new InvalidOperationException("fixture name only");
      var edit=FocusedName(app,preview,worker,dialog,title);
      var current=ReadName(edit);
      if((current!="Lexift Next.mp4"&&current!="Lexift Next")||
         edit!=FocusedName(app,preview,worker,dialog,title)||
         SendMessageTimeoutW(edit,12 /* WM_SETTEXT */,IntPtr.Zero,generated,3,500,out var ok)==IntPtr.Zero||
         ok==IntPtr.Zero||edit!=FocusedName(app,preview,worker,dialog,title)||
         ReadName(edit)!=generated||edit!=FocusedName(app,preview,worker,dialog,title))
        throw new InvalidOperationException("test filename mismatch");
    }
    public static int DragState(int app, IntPtr window) {
      uint thread=GetWindowThreadProcessId(window,out uint who);
      if(thread==0||who!=app||!IsWindowVisible(window)||GetForegroundWindow()!=window)
        throw new InvalidOperationException("wrong active test thread");
      var state=new GuiThread{cbSize=(uint)Marshal.SizeOf<GuiThread>()};
      if(!GetGUIThreadInfo(thread,ref state))throw new InvalidOperationException("thread state unavailable");
      return (state.capture==window?1:0)|(state.move==window?2:0)|((state.flags&2)!=0?4:0);
    }
    public static void CancelMoving(int app,IntPtr window) {
      if(DragState(app,window)!=7||GetAsyncKeyState(1)>=0||
         SendMessageTimeoutW(window,0x001f,IntPtr.Zero,IntPtr.Zero,3,500,out _)==IntPtr.Zero)
        throw new InvalidOperationException("active move cancellation rejected");
    }
    [DllImport("user32.dll")] static extern bool GetCursorPos(out Point point);
    // Synchronously request loss of a real GPUI client capture while the
    // pointer and its eventual button-up are still over the same test HWND.
    public static int CancelPreviewPointer(int app, IntPtr window) {
      if (DragState(app,window)!=1 || GetAsyncKeyState(1)>=0 ||
          !GetCursorPos(out var at) || WindowFromPoint(at)!=window ||
          SendMessageTimeoutW(window,0x001f,IntPtr.Zero,IntPtr.Zero,3,500,out _)==IntPtr.Zero ||
          GetAsyncKeyState(1)>=0 || !GetCursorPos(out at) || WindowFromPoint(at)!=window)
        throw new InvalidOperationException("owned client capture cancellation rejected");
      return DragState(app,window);
    }
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
    // No foreign handles or window strings enter the recording receipt.
    public static string Target(int app, IntPtr tools, IntPtr plane, IntPtr bar, int x, int y) {
      var hit=WindowFromPoint(new Point{x=x,y=y});
      if(GetWindowThreadProcessId(hit,out uint pid)==0 || pid!=app)return "outside";
      return hit==tools?"tools":hit==plane?"plane":hit==bar?"bar":"other-owned";
    }
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window,uint mode);
    public static int[] RightEdge(int app,IntPtr window,int start,int y) {
      if(GetWindowThreadProcessId(window,out uint pid)==0||pid!=app||GetForegroundWindow()!=window)
        throw new InvalidOperationException("wrong preview");
      var hits=new List<int>();
      for(int x=start-12;x<=start+15;x++){
        if(WindowFromPoint(new Point{x=x,y=y})!=window){hits.Add(-2);continue;}
        int coordinates=(x&65535)|((y&65535)<<16);
        hits.Add(SendMessageTimeoutW(window,0x84,IntPtr.Zero,(IntPtr)coordinates,3,250,out var hit)!=IntPtr.Zero?
            (int)hit:-3);
      }
      return hits.ToArray();
    }
    public static IntPtr ConfirmTarget(int worker,IntPtr dialog,IntPtr popup,int x,int y) {
      if(Confirmation(worker,dialog)!=popup||popup==IntPtr.Zero)throw new InvalidOperationException("lost prompt");
      var h=WindowFromPoint(new Point{x=x,y=y});
      if(GetAncestor(h,2)!=popup||GetWindowThreadProcessId(h,out uint owner)==0||owner!=worker)
        throw new InvalidOperationException("foreign prompt target");
      return h;
    }
    public static IntPtr Confirmation(int worker, IntPtr dialog) {
      var box=GetForegroundWindow();
      if(GetWindowThreadProcessId(dialog,out uint main)==0||main!=worker||
         GetWindowThreadProcessId(box,out uint child)==0||child!=worker||
         box==dialog||GetWindow(box,4)!=dialog||!IsWindowVisible(box))return IntPtr.Zero;
      var name=new StringBuilder(96);
      return GetClassNameW(box,name,96)>0&&name.ToString()=="#32770" ? box : IntPtr.Zero;
    }
    public static void EscapeDuringDrag(int app, IntPtr window) {
      if(GetWindowThreadProcessId(window,out uint who)==0||who!=app||GetForegroundWindow()!=window||
         !IsWindowVisible(window)||GetAsyncKeyState(1)>=0)
          throw new InvalidOperationException("expected active app drag");
      foreach(int key in new[]{2,4,16,17,18,27,91,92})
        if(GetAsyncKeyState(key)<0)throw new InvalidOperationException("additional input active");
      var inputs=new[]{new Input{type=1,key=27},new Input{type=1,key=27,flags=2}};
      if(SendInput(2,inputs,Marshal.SizeOf<Input>())!=2)throw new InvalidOperationException("drag escape rejected");
    }
    // Only the two recording combinations, only after checking that these
    // controls are foreground and the runner observed both keys as unowned.
    public static void Shortcut(int app,IntPtr window, bool f10) {
      if(GetWindowThreadProcessId(window,out uint who)==0||who!=app||GetForegroundWindow()!=window||!IsWindowVisible(window))
        throw new InvalidOperationException("invalid hotkey focus");
      ushort key=(ushort)(f10?121:120);
      foreach (int token in new[]{16,17,18,91,92,(int)key})
        if(GetAsyncKeyState(token)<0)throw new InvalidOperationException("modifier already held");
      var inputs=new[]{new Input{type=1,key=17},new Input{type=1,key=18},
          new Input{type=1,key=key},new Input{type=1,key=key,flags=2},
          new Input{type=1,key=18,flags=2},new Input{type=1,key=17,flags=2}};
      if(SendInput(6,inputs,Marshal.SizeOf<Input>())!=6)throw new InvalidOperationException("could not invoke shortcut");
    }
  }
}
