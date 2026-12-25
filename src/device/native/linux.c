// Adapted from Videron's libsecret bridge for the Rust credential namespace.

#include <stddef.h>

enum { VD_SECRET_STORE = 1, VD_SECRET_LOAD, VD_SECRET_DELETE };
enum { VD_SECRET_OK, VD_SECRET_UNAVAILABLE, VD_SECRET_MISSING, VD_SECRET_FAILED };
#include <dlfcn.h>
#include <stdint.h>
#include <string.h>

// Use the public libsecret-1 ABI without requiring its headers or a keyring
// on machines that only use passwords. Resolve GLib through the same handle.
typedef struct _SecretService Service;
typedef struct _SecretCollection Collection;
typedef struct _SecretSchema Schema;
typedef struct _SecretItem Item;
typedef struct _SecretValue Value;
typedef struct _GHashTable Attributes;
typedef struct _GCancellable Cancel;
typedef struct _GError Error;
typedef struct _GList {
    void *data;
    struct _GList *next, *prev;
} List;

enum {
    SECRET_SERVICE_OPEN_SESSION = 1 << 1,
    SECRET_SCHEMA_ATTRIBUTE_STRING = 0,
    SECRET_ITEM_CREATE_REPLACE = 1 << 1,
    SECRET_SEARCH_LOAD_SECRETS = 1 << 3,
};

#define LIBSECRET_API(X) \
    X(uintptr_t, secret_service_get_type, void) \
    X(Service *, secret_service_open_sync, uintptr_t, const char *, unsigned, Cancel *, Error **) \
    X(const char *, secret_service_get_session_algorithms, Service *) \
    X(Collection *, secret_collection_for_alias_sync, Service *, const char *, unsigned, Cancel *, Error **) \
    X(int, secret_collection_get_locked, Collection *) \
    X(Schema *, secret_schema_new, const char *, unsigned, ...) \
    X(void, secret_schema_unref, Schema *) \
    X(Attributes *, secret_attributes_build, const Schema *, ...) \
    X(Value *, secret_value_new, const char *, ptrdiff_t, const char *) \
    X(const char *, secret_value_get, Value *, size_t *) \
    X(void, secret_value_unref, Value *) \
    X(Item *, secret_item_create_sync, Collection *, const Schema *, Attributes *, const char *, Value *, unsigned, Cancel *, Error **) \
    X(List *, secret_collection_search_sync, Collection *, const Schema *, Attributes *, unsigned, Cancel *, Error **) \
    X(int, secret_item_get_locked, Item *) \
    X(Value *, secret_item_get_secret, Item *) \
    X(int, secret_item_delete_sync, Item *, Cancel *, Error **) \
    X(Cancel *, g_cancellable_new, void) \
    X(void, g_cancellable_cancel, Cancel *) \
    X(void, g_object_unref, void *) \
    X(void, g_error_free, Error *) \
    X(void, g_list_free_full, List *, void (*)(void *)) \
    X(void, g_hash_table_unref, Attributes *)

#define DECLARE(ret, name, ...) static ret (*name)(__VA_ARGS__);
LIBSECRET_API(DECLARE)

// Called once from Rust. A loaded GObject library must remain resident.
int vd_secret_init(void) {
    void *lib = dlopen("libsecret-1.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return 0;
#define RESOLVE(ret, name, ...) if (!(name = dlsym(lib, #name))) return 0;
    LIBSECRET_API(RESOLVE)
    return 1;
}

void *vd_secret_cancellable(void) { return g_cancellable_new(); }
void vd_secret_cancel(void *cancel) { g_cancellable_cancel(cancel); }
void vd_secret_release(void *cancel) { g_object_unref(cancel); }

static int save_key(Collection *collection, Schema *schema, Attributes *attrs,
                    const void *data, size_t size, Cancel *cancel) {
    Value *value = secret_value_new(data, size, "application/octet-stream");
    if (!value) return VD_SECRET_FAILED;
    Item *item = secret_item_create_sync(collection, schema, attrs, "Videron Rust saved unlock",
                                        value, SECRET_ITEM_CREATE_REPLACE, cancel, NULL);
    secret_value_unref(value);
    if (!item) return VD_SECRET_FAILED;
    g_object_unref(item);
    return VD_SECRET_OK;
}

static int read_key(Item *item, void *buffer, size_t capacity, size_t *written) {
    Value *value = secret_item_get_secret(item);
    if (!value) return VD_SECRET_FAILED;
    size_t size = 0;
    const char *data = secret_value_get(value, &size);
    int status = VD_SECRET_FAILED;
    if (data && size && size <= capacity) {
        memcpy(buffer, data, size);
        *written = size;
        status = VD_SECRET_OK;
    }
    secret_value_unref(value);
    return status;
}

int vd_secret_run(int op, void *cancel, const char *account, void *buffer, size_t size, size_t *written) {
    // Keep discovery and the actual operation on the same encrypted session.
    // libsecret may negotiate "plain" on peers without DH support. Fail closed.
    Service *service = secret_service_open_sync(secret_service_get_type(), NULL,
                                                SECRET_SERVICE_OPEN_SESSION, cancel, NULL);
    if (!service) return VD_SECRET_UNAVAILABLE;
    int status = VD_SECRET_UNAVAILABLE;
    Collection *collection = NULL;
    Schema *schema = NULL;
    Attributes *attrs = NULL;
    List *items = NULL;
    Error *error = NULL;
    const char *algorithm = secret_service_get_session_algorithms(service);
    if (!algorithm || strcmp(algorithm, "dh-ietf1024-sha256-aes128-cbc-pkcs7")) goto done;
    collection = secret_collection_for_alias_sync(service, "default", 0, cancel, NULL);
    if (!collection || secret_collection_get_locked(collection)) goto done;

    status = VD_SECRET_FAILED;
    schema = secret_schema_new("com.videron.rust.saved-unlock.v1", 0,
                               "account", SECRET_SCHEMA_ATTRIBUTE_STRING, NULL);
    if (!schema) goto done;
    attrs = secret_attributes_build(schema, "account", account, NULL);
    if (!attrs) goto done;
    if (op == VD_SECRET_STORE) {
        status = save_key(collection, schema, attrs, buffer, size, cancel);
        goto done;
    }

    // Never request SECRET_SEARCH_UNLOCK. Forgetting an item should not
    // retrieve its secret or open the keyring's unlock prompt.
    unsigned flags = op == VD_SECRET_LOAD ? SECRET_SEARCH_LOAD_SECRETS : 0;
    items = secret_collection_search_sync(collection, schema, attrs, flags, cancel, &error);
    if (error) goto done;
    if (!items) {
        status = VD_SECRET_MISSING;
    } else if (secret_item_get_locked(items->data)) {
        status = VD_SECRET_UNAVAILABLE;
    } else if (op == VD_SECRET_DELETE) {
        if (secret_item_delete_sync(items->data, cancel, NULL)) status = VD_SECRET_OK;
    } else if (op == VD_SECRET_LOAD) {
        status = read_key(items->data, buffer, size, written);
    }

done:
    if (error) g_error_free(error);
    if (items) g_list_free_full(items, g_object_unref);
    if (attrs) g_hash_table_unref(attrs);
    if (schema) secret_schema_unref(schema);
    if (collection) g_object_unref(collection);
    g_object_unref(service);
    return status;
}
