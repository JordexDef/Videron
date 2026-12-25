// Adapted from Videron's macOS keychain bridge for the Rust credential namespace.

#define __STDC_WANT_LIB_EXT1__ 1
#include <Security/Security.h>
#include <limits.h>
#include <string.h>

// App-specific ACLs without a provisioning profile are a feature of the
// file-based keychain. The legacy API lets us target it explicitly.
#pragma clang diagnostic ignored "-Wdeprecated-declarations"

static const char service[] = "com.videron.rust.saved-unlock.v1";
static const char label[] = "Videron Rust saved unlock";

typedef struct {
    SecKeychainRef keychain;
    Boolean restoreInteraction;
} keychainScope;

// The Rust caller serializes access. The legacy API's interaction preference
// is process-local. Do not leave it changed after any operation.
static OSStatus openScope(keychainScope *scope) {
    Boolean interactionAllowed = false;
    OSStatus status = SecKeychainGetUserInteractionAllowed(&interactionAllowed);
    if (status != errSecSuccess)
        return status;
    if (interactionAllowed) {
        status = SecKeychainSetUserInteractionAllowed(false);
        if (status != errSecSuccess)
            return status;
        scope->restoreInteraction = true;
    }

    status = SecKeychainCopyDomainDefault(kSecPreferencesDomainUser, &scope->keychain);
    if (status != errSecSuccess)
        return status;
    char path[PATH_MAX + 1] = {0};
    UInt32 pathLength = PATH_MAX;
    status = SecKeychainGetPath(scope->keychain, &pathLength, path);
    if (status != errSecSuccess)
        return status;
    const char *filename = strrchr(path, '/');
    if (!filename || (strcmp(filename, "/login.keychain-db") &&
                      strcmp(filename, "/login.keychain")))
        return errSecNoDefaultKeychain;

    SecKeychainStatus state = 0;
    status = SecKeychainGetStatus(scope->keychain, &state);
    if (status == errSecSuccess && !(state & kSecUnlockStateStatus))
        return errSecInteractionNotAllowed;
    return status;
}

static OSStatus closeScope(keychainScope *scope, OSStatus status) {
    if (scope->keychain)
        CFRelease(scope->keychain);
    if (scope->restoreInteraction) {
        OSStatus restored = SecKeychainSetUserInteractionAllowed(true);
        if (restored != errSecSuccess)
            return restored;
    }
    return status;
}

static OSStatus checkSigned(void) {
    // An unsigned executable must not accidentally rely on a path-based ACL.
    SecCodeRef self = NULL;
    OSStatus status = SecCodeCopySelf(kSecCSDefaultFlags, &self);
    if (status == errSecSuccess)
        status = SecCodeCheckValidity(self, kSecCSDefaultFlags, NULL);
    if (self)
        CFRelease(self);
    return status;
}

static OSStatus findItem(SecKeychainRef keychain, const char *account, UInt32 accountLength,
                         UInt32 *length, void **value, SecKeychainItemRef *item) {
    return SecKeychainFindGenericPassword(keychain, sizeof(service) - 1, service,
                                         accountLength, account, length, value, item);
}

static OSStatus deleteItem(SecKeychainRef keychain, const char *account, UInt32 accountLength) {
    SecKeychainItemRef item = NULL;
    OSStatus status = findItem(keychain, account, accountLength, NULL, NULL, &item);
    if (status == errSecSuccess)
        status = SecKeychainItemDelete(item);
    if (item)
        CFRelease(item);
    return status;
}

OSStatus videron_saved_keychain_delete(const char *account, UInt32 accountLength) {
    keychainScope scope = {0};
    OSStatus status = openScope(&scope);
    if (status == errSecSuccess)
        status = deleteItem(scope.keychain, account, accountLength);
    return closeScope(&scope, status);
}

static OSStatus createItem(SecKeychainRef keychain, SecAccessRef access,
                           const char *account, UInt32 accountLength,
                           const void *value, UInt32 length) {
    SecKeychainAttribute fields[] = {
        {kSecServiceItemAttr, sizeof(service) - 1, (void *)service},
        {kSecAccountItemAttr, accountLength, (void *)account},
        {kSecLabelItemAttr, sizeof(label) - 1, (void *)label},
    };
    SecKeychainAttributeList attributes = {sizeof(fields) / sizeof(fields[0]), fields};
    return SecKeychainItemCreateFromContent(kSecGenericPasswordItemClass, &attributes,
                                            length, value, keychain, access, NULL);
}

OSStatus videron_saved_keychain_store(const char *account, UInt32 accountLength,
                                     const void *value, UInt32 length) {
    OSStatus status = checkSigned();
    if (status != errSecSuccess)
        return status;
    keychainScope scope = {0};
    status = openScope(&scope);
    SecAccessRef access = NULL;
    // NULL applies the restricted ACL to the currently running signed app.
    if (status == errSecSuccess)
        status = SecAccessCreate(CFSTR("Videron Rust saved unlock"), NULL, &access);
    if (status == errSecSuccess)
        status = createItem(scope.keychain, access, account, accountLength, value, length);
    if (status == errSecDuplicateItem) {
        // A re-enrollment keeps the opaque account and the existing item ACL.
        SecKeychainItemRef item = NULL;
        status = findItem(scope.keychain, account, accountLength, NULL, NULL, &item);
        if (status == errSecSuccess)
            status = SecKeychainItemModifyAttributesAndData(item, NULL, length, value);
        if (item)
            CFRelease(item);
    }
    if (access)
        CFRelease(access);
    return closeScope(&scope, status);
}

OSStatus videron_saved_keychain_load(const char *account, UInt32 accountLength,
                                    void *value, UInt32 capacity, UInt32 *length) {
    OSStatus status = checkSigned();
    if (status != errSecSuccess)
        return status;
    keychainScope scope = {0};
    status = openScope(&scope);
    UInt32 secretLength = 0;
    void *secret = NULL;
    if (status == errSecSuccess)
        status = findItem(scope.keychain, account, accountLength, &secretLength, &secret, NULL);
    if (status == errSecSuccess) {
        if (!secret || !secretLength || secretLength > capacity) {
            status = errSecDecode;
        } else {
            memcpy(value, secret, secretLength);
            *length = secretLength;
        }
    }
    if (secret) {
        memset_s(secret, secretLength, 0, secretLength);
        SecKeychainItemFreeContent(NULL, secret);
    }
    return closeScope(&scope, status);
}
