#include <stddef.h>

enum { VDMicrophoneDenied = 1, VDMicrophoneMissing = 2, VDMicrophoneFailed = 3 };
enum { VDMicrophoneSampleRate = 16000 };

char *videronMicrophoneDevices(void);
int videronMicrophoneAuthorize(void);
void *videronMicrophoneStart(const char *preferred, char **label, int *status);
size_t videronMicrophoneRead(void *handle, void *target, size_t capacity, int *ended);
size_t videronMicrophoneFinish(void *handle, void *target, size_t capacity);
void videronMicrophoneStop(void *handle);
