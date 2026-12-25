// Optional MinGW build helper for GPUI 0.3.0 on a machine without fxc.exe.
// Only the two D3D11 stages used by gpui_renderer_d3d11 are needed.
#define COBJMACROS
#include <stdio.h>
#include <string.h>
#include <d3dcompiler.h>
int wmain(int argc, wchar_t **argv) {
    char target[32], entry[128];
    if (argc < 10 || wcscmp(argv[2], L"/T") || wcscmp(argv[4], L"/E") ||
        wcscmp(argv[6], L"/Fo") ||
        !WideCharToMultiByte(CP_UTF8,0,argv[3],-1,target,sizeof(target),NULL,NULL) ||
        !WideCharToMultiByte(CP_UTF8,0,argv[5],-1,entry,sizeof(entry),NULL,NULL)) return 2;
    ID3DBlob *code = NULL, *errors = NULL;
    UINT flags = wcscmp(argv[8], L"/Od") == 0 ? D3DCOMPILE_SKIP_OPTIMIZATION | D3DCOMPILE_DEBUG : D3DCOMPILE_OPTIMIZATION_LEVEL3;
    HRESULT result = D3DCompileFromFile(argv[argc-1],NULL,NULL,entry,target,flags,0,&code,&errors);
    if(errors) {
        fwrite(ID3D10Blob_GetBufferPointer(errors),1,ID3D10Blob_GetBufferSize(errors),stderr);
        ID3D10Blob_Release(errors);
    }
    if(FAILED(result)) return 1;
    FILE *out = _wfopen(argv[7], L"wb");
    size_t size = ID3D10Blob_GetBufferSize(code);
    int ok = out && fwrite(ID3D10Blob_GetBufferPointer(code),1,size,out) == size;
    if(out && fclose(out)) ok = 0;
    ID3D10Blob_Release(code);
    return ok ? 0 : 1;
}
