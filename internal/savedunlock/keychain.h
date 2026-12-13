#include <Security/Security.h>

OSStatus videron_saved_keychain_available(void);
OSStatus videron_saved_keychain_store(const char *account, UInt32 accountLength,
                                     const void *value, UInt32 length);
OSStatus videron_saved_keychain_load(const char *account, UInt32 accountLength,
                                    void *value, UInt32 capacity, UInt32 *length);
OSStatus videron_saved_keychain_delete(const char *account, UInt32 accountLength);
