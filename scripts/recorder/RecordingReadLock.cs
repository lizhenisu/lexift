using Microsoft.Win32.SafeHandles;
using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Threading;

namespace Lexift.Recording {
  // A short, read-only fault on one test MP4 after the sink drops its writer.
  // File identity remains protected by the application's delete-on-close lease.
  public sealed class RecordingReadLock : IDisposable {
    [StructLayout(LayoutKind.Sequential)] struct FileInfo {
      public FileAttributes attributes;
      public System.Runtime.InteropServices.ComTypes.FILETIME created, accessed, written;
      public uint volume,sizeHigh,sizeLow,links,indexHigh,indexLow;
    }
    [DllImport("kernel32.dll",SetLastError=true,CharSet=CharSet.Unicode)]
    static extern SafeFileHandle CreateFileW(string name,uint access,FileShare share,IntPtr security,
        FileMode mode,uint flags,IntPtr template);
    [DllImport("kernel32.dll",SetLastError=true)]
    static extern bool GetFileInformationByHandle(SafeFileHandle handle,out FileInfo information);
    readonly FileStream source;
    public long Length {get;}
    public string Digest {get;}
    public RecordingReadLock(string profile,string path) {
      var root=new DirectoryInfo(profile);
      var expected=Path.Combine(root.FullName,"Recording");
      if(!Guid.TryParseExact(root.Name,"N",out _)||
         !String.Equals(expected,Path.GetDirectoryName(path),StringComparison.OrdinalIgnoreCase)||
         !Path.GetFileName(path).StartsWith("lexift-next-",StringComparison.Ordinal)||
         !path.EndsWith(".part.mp4",StringComparison.Ordinal))
        throw new ArgumentException("invalid recording fixture");
      var timer=Stopwatch.StartNew();
      while(true){
        // GENERIC_READ, OPEN_REPARSE_POINT. Excluding FILE_SHARE_WRITE
        // ensures the lock can never interrupt the sink before finalization.
        var handle=CreateFileW(path,0x80000000,FileShare.Read|FileShare.Delete,IntPtr.Zero,
            FileMode.Open,0x00200000,IntPtr.Zero);
        if(handle.IsInvalid){
          var code=Marshal.GetLastWin32Error();
          handle.Dispose();
          if(code!=32||timer.ElapsedMilliseconds>3600)throw new IOException("sealed source unavailable");
          Thread.Sleep(2);
          continue;
        }
        try {
          if(!GetFileInformationByHandle(handle,out var info)||info.links!=1||
             (info.attributes&(FileAttributes.Directory|FileAttributes.ReparsePoint))!=0||
             info.sizeHigh!=0||info.sizeLow<512||info.sizeLow>64*1024*1024)
            throw new IOException("unexpected recording file identity");
          source=new FileStream(handle,FileAccess.Read);
          Length=source.Length;
          source.Lock(0,1);
          var denied=false;
          try {
            using var other=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read|FileShare.Delete);
            _=other.ReadByte();
          } catch(IOException ex) when((ex.HResult&0xffff)==33){denied=true;}
          if(!denied)throw new IOException("first-byte read was not denied");
          Digest=Convert.ToHexString(SHA256.HashData(source));
          if(source.Position!=Length)throw new IOException("partial fixture digest");
          break;
        } catch {
          handle.Dispose();
          throw;
        }
      }
    }
    public void Dispose() {
      try {source.Unlock(0,1);}
      finally {source.Dispose();}
    }
  }
}
