"""Windows x64 fallback: periodic snapshots, not context-switch events."""
import ctypes as c
import struct
import time
import json
from thread_names import describe


def sample(parent,done,dest):
    # SYSTEM_PROCESS_INFORMATION + SYSTEM_THREAD_INFORMATION on Windows x64.
    if c.sizeof(c.c_void_p)!=8:
        raise RuntimeError("64-bit Python required")
    query=c.WinDLL("ntdll").NtQuerySystemInformation
    buf=c.create_string_buffer(8<<20)
    size=c.c_ulong()
    names={}
    refresh=0
    with (dest/"threads.csv").open("w",buffering=262144) as out:
        out.write("qpc_us,pid,tid,state,reason,switches,cpu100ns\n")
        while not done.wait(.023):
            before=time.perf_counter_ns()
            status=query(5,buf,len(buf),c.byref(size))
            if status==-1073741820:
                buf=c.create_string_buffer(2*size.value)
                continue
            if status:
                raise OSError(status)
            clock=(before+time.perf_counter_ns())//2000
            off=0
            new=[]
            refresh+=1
            while off+256<=size.value:
                step,count=struct.unpack_from("<II",buf,off)
                pid,ppid=struct.unpack_from("<QQ",buf,off+80)
                if ppid==parent:
                    if 256+80*count>(step or size.value-off):
                        raise ValueError("Unsupported process structure")
                    for i in range(count):
                        base=off+256+i*80
                        kernel,user=struct.unpack_from("<QQ",buf,base)
                        owner,tid=struct.unpack_from("<QQ",buf,base+40)
                        switches,state,why=struct.unpack_from("<III",buf,base+64)
                        if owner!=pid or state>10:
                            raise ValueError("Unsupported thread structure")
                        if str(tid) not in names or (refresh%60==0 and not names[str(tid)][1]):
                            new.append((pid,tid))
                        out.write(f"{clock},{pid},{tid},{state},{why},{switches},{kernel+user}\n")
                if not step:
                    break
                off+=step
            if new:
                names.update(describe(new))
    (dest/"names.json").write_text(json.dumps(names))
