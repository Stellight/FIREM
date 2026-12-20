using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Threading;
using System.Runtime.InteropServices;

// Sample the disposable UI process and descendants, including transient service RPCs.
public sealed class FiremTreeMeter : IDisposable {
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct Entry {
        public uint size, usage, id;
        public UIntPtr heap;
        public uint module, threads, parent, priority, flags;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=260)] public string name;
    }
    [DllImport("kernel32.dll")] static extern IntPtr CreateToolhelp32Snapshot(uint flags,uint pid);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern bool Process32First(IntPtr h,ref Entry e);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern bool Process32Next(IntPtr h,ref Entry e);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    readonly uint root;
    readonly Thread thread;
    volatile bool stop;
    public long Peak, RootAtPeak, PeakPrivateBytes;
    public int Samples, MaxProcesses;
    public string Error, PeakDetails;
    public FiremTreeMeter(uint pid) {
        root=pid;
        thread=new Thread(Measure) { IsBackground=true };
        thread.Start();
    }
    void Measure() {
        try {
            while(!stop) {
                var tree=new Dictionary<uint,uint>();
                var snap=CreateToolhelp32Snapshot(2,0);
                if(snap==new IntPtr(-1)) throw new Exception("Cannot capture process tree");
                try {
                    var row=new Entry { size=(uint)Marshal.SizeOf(typeof(Entry)) };
                    if(!Process32First(snap,ref row)) throw new Exception("Empty process tree");
                    do { tree[row.id]=row.parent; } while(Process32Next(snap,ref row));
                } finally { CloseHandle(snap); }
                // Windows keeps the original parent PID after exit. A newly started
                // service may reuse it, so validate birth order at every edge.
                var ids=new Dictionary<uint,DateTime>();
                var details=new List<string>();
                long bytes=0, desktop=0, committed=0;
                var queue=new Queue<uint>();
                queue.Enqueue(root);
                while(queue.Count!=0) {
                    uint id=queue.Dequeue();
                    try {
                        using(var proc=Process.GetProcessById((int)id)) {
                            var born=proc.StartTime.ToUniversalTime();
                            if(id!=root && born<ids[tree[id]]) continue;
                            long size=proc.WorkingSet64;
                            long privateBytes=proc.PrivateMemorySize64;
                            details.Add(proc.ProcessName+"#"+id+"="+size);
                            ids.Add(id,born);
                            committed+=privateBytes;
                            if(id==root) desktop=size;
                            bytes+=size;
                        }
                        foreach(var child in tree)
                            if(child.Value==id && !ids.ContainsKey(child.Key)) queue.Enqueue(child.Key);
                    }
                    catch(ArgumentException) { if(id==root) throw; }
                    catch(InvalidOperationException) { if(id==root) throw; }
                    catch(System.ComponentModel.Win32Exception e) {
                        if(id==root || (e.NativeErrorCode!=87 && e.NativeErrorCode!=1168)) throw;
                    }
                }
                if(bytes>Peak) {
                    Peak=bytes; RootAtPeak=desktop;
                    PeakDetails=String.Join(", ",details);
                }
                PeakPrivateBytes=Math.Max(PeakPrivateBytes,committed);
                MaxProcesses=Math.Max(ids.Count,MaxProcesses);
                Samples++;
                Thread.Sleep(12);
            }
        } catch(Exception ex) { Error=ex.Message; }
    }
    public void Dispose() { stop=true; thread.Join(); }
}
