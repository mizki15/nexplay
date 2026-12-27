// Extract kernel thread transitions from a WPR QPC trace. No live session
// access is needed. Only emit records for the two requested thread IDs.
#include <windows.h>
#include <evntrace.h>
#include <evntcons.h>
#include <stdio.h>
#include <stdlib.h>

static const GUID thread_provider = {0x3d6fa8d1,0xfe05,0x11d0,{0x9d,0xda,0,0xc0,0x4f,0xd7,0xba,0x7c}};
static ULONG ids[2];
static LONGLONG freq;
static unsigned count;

static void emit(PEVENT_RECORD e, ULONG id, const char *transition, int state) {
    if (id!=ids[0] && id!=ids[1]) return;
    double us=e->EventHeader.TimeStamp.QuadPart*(1000000.0/freq);
    printf("%.0f,%lu,%s,%d\n",us,id,transition,state);
    count++;
}
static void WINAPI receive(PEVENT_RECORD e) {
    if (!IsEqualGUID(&e->EventHeader.ProviderId,&thread_provider)) return;
    BYTE op=e->EventHeader.EventDescriptor.Opcode;
    const BYTE *p=e->UserData;
    ULONG a,b;
    if (op==36 && e->UserDataLength>=16) {
        memcpy(&a,p,4);
        memcpy(&b,p+4,4);
        emit(e,b,"out",p[14]);
        emit(e,a,"in",2);
    } else if (op==50 && e->UserDataLength>=4) {
        memcpy(&a,p,4);
        emit(e,a,"ready",1);
    }
}

int wmain(int argc,wchar_t **argv) {
    if (argc!=4) return 2;
    for (int i=0;i<2;i++) {
        ids[i]=wcstoul(argv[i+2],NULL,10);
        if (!ids[i]) return 2;
    }
    EVENT_TRACE_LOGFILEW file={0};
    file.LogFileName=argv[1];
    file.ProcessTraceMode=PROCESS_TRACE_MODE_EVENT_RECORD|PROCESS_TRACE_MODE_RAW_TIMESTAMP;
    file.EventRecordCallback=receive;
    TRACEHANDLE trace=OpenTraceW(&file);
    if (trace==INVALID_PROCESSTRACE_HANDLE) {
        fprintf(stderr,"OpenTrace error %lu\n",GetLastError());
        return 1;
    }
    freq=file.LogfileHeader.PerfFreq.QuadPart;
    if (freq<=0 || (file.LogfileHeader.ReservedFlags&3)!=1) {
        fprintf(stderr,"Expected a QPC trace\n");
        CloseTrace(trace);
        return 1;
    }
    puts("qpc_us,tid,transition,state");
    ULONG rc=ProcessTrace(&trace,1,NULL,NULL);
    CloseTrace(trace);
    if (rc || !count || file.LogfileHeader.EventsLost || file.LogfileHeader.BuffersLost) {
        fprintf(stderr,"Check trace: rc=%lu records=%u lost=%lu buffersLost=%lu\n",
            rc,count,file.LogfileHeader.EventsLost,file.LogfileHeader.BuffersLost);
        return 1;
    }
    return 0;
}
