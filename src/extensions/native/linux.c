// Optional WebKitGTK 4.1 helper. Only the helper loads GTK; the map binary
// can start and build without any WebKitGTK or GTK development packages.
#include "host.h"
#include <dlfcn.h>
#include <stddef.h>
#include <string.h>
#include <unistd.h>

typedef void *Ptr;
typedef void (*Signal)(void);
typedef void (*Ready)(Ptr, Ptr, Ptr);
typedef int (*Tick)(Ptr);
#define API(X) \
 X(int, gtk_init_check, (int *, char ***)) \
 X(Ptr, gtk_window_new, (int)) \
 X(void, gtk_window_set_title, (Ptr, const char *)) \
 X(void, gtk_window_set_default_size, (Ptr, int, int)) \
 X(void, gtk_container_add, (Ptr, Ptr)) \
 X(void, gtk_widget_show_all, (Ptr)) \
 X(void, gtk_drag_dest_unset, (Ptr)) \
 X(void, gtk_main, (void)) \
 X(void, gtk_main_quit, (void)) \
 X(unsigned long, g_signal_connect_data, (Ptr, const char *, Signal, Ptr, void (*)(Ptr,Ptr), int)) \
 X(unsigned, g_idle_add, (Tick, Ptr)) \
 X(Ptr, g_bytes_new, (const void *,size_t)) \
 X(void, g_bytes_unref, (Ptr)) \
 X(void, g_free, (Ptr)) \
 X(Ptr, webkit_web_context_new_ephemeral, (void)) \
 X(void, webkit_web_context_set_sandbox_enabled, (Ptr,int)) \
 X(int, webkit_web_context_get_sandbox_enabled, (Ptr)) \
 X(Ptr, webkit_web_view_new_with_context, (Ptr)) \
 X(int, webkit_web_view_is_ephemeral, (Ptr)) \
 X(Ptr, webkit_web_view_get_settings, (Ptr)) \
 X(void, webkit_settings_set_enable_webrtc, (Ptr,int)) \
 X(void, webkit_settings_set_enable_media_stream, (Ptr,int)) \
 X(void, webkit_settings_set_enable_dns_prefetching, (Ptr,int)) \
 X(void, webkit_settings_set_enable_html5_local_storage, (Ptr,int)) \
 X(void, webkit_settings_set_javascript_can_open_windows_automatically, (Ptr,int)) \
 X(void, webkit_settings_set_javascript_can_access_clipboard, (Ptr,int)) \
 X(void, webkit_settings_set_allow_file_access_from_file_urls, (Ptr,int)) \
 X(void, webkit_settings_set_allow_universal_access_from_file_urls, (Ptr,int)) \
 X(void, webkit_settings_set_enable_developer_extras, (Ptr,int)) \
 X(void, webkit_web_view_load_html, (Ptr,const char *, const char *)) \
 X(void, webkit_web_view_evaluate_javascript, (Ptr,const char *,ptrdiff_t,const char *,const char *,Ptr,Ready,Ptr)) \
 X(Ptr, webkit_web_view_get_user_content_manager, (Ptr)) \
 X(int, webkit_user_content_manager_register_script_message_handler, (Ptr,const char *)) \
 X(Ptr, webkit_user_content_filter_store_new, (const char *)) \
 X(void, webkit_user_content_filter_store_save, (Ptr,const char *,Ptr,Ptr,Ready,Ptr)) \
 X(Ptr, webkit_user_content_filter_store_save_finish, (Ptr,Ptr,Ptr *)) \
 X(void, webkit_user_content_manager_add_filter, (Ptr,Ptr)) \
 X(Ptr, webkit_navigation_policy_decision_get_request, (Ptr)) \
 X(Ptr, webkit_response_policy_decision_get_request, (Ptr)) \
 X(const char *, webkit_uri_request_get_uri, (Ptr)) \
 X(void, webkit_policy_decision_ignore, (Ptr)) \
 X(void, webkit_permission_request_deny, (Ptr)) \
 X(void, webkit_file_chooser_request_cancel, (Ptr)) \
 X(Ptr, webkit_javascript_result_get_js_value, (Ptr)) \
 X(int, jsc_value_is_string, (Ptr)) \
 X(char *, jsc_value_to_string, (Ptr))

#define DECLARE(result, name, args) static result (*name) args;
API(DECLARE)
#undef DECLARE

static Ptr window, view, manager;
static const char *host;
static vd_next_fn next;
static vd_release_fn release;
static vd_event_fn event;
static int status = 1;

static void close_window(Ptr widget, Ptr data) {
    (void)widget; (void)data;
    status = 0;
    gtk_main_quit();
}

static void crashed(Ptr widget, int reason, Ptr data) {
    (void)widget; (void)reason; (void)data;
    gtk_main_quit();
}

static int deny_permission(Ptr widget, Ptr request, Ptr data) {
    (void)widget; (void)data;
    webkit_permission_request_deny(request);
    return 1;
}

static int deny_file(Ptr widget, Ptr request, Ptr data) {
    (void)widget; (void)data;
    webkit_file_chooser_request_cancel(request);
    return 1;
}

static int deny(Ptr widget, Ptr request, Ptr data) {
    (void)widget; (void)request; (void)data;
    return 1;
}

static int no_menu(Ptr widget, Ptr menu, Ptr input, Ptr hit, Ptr data) {
    (void)widget; (void)menu; (void)input; (void)hit; (void)data;
    return 1;
}

static int decide(Ptr widget, Ptr decision, int kind, Ptr data) {
    (void)widget; (void)data;
    // NAVIGATION_ACTION and RESPONSE only. Never open a new window.
    Ptr request = kind == 0 ? webkit_navigation_policy_decision_get_request(decision) :
                  kind == 2 ? webkit_response_policy_decision_get_request(decision) : NULL;
    const char *uri = request ? webkit_uri_request_get_uri(request) : NULL;
    if (uri && (!strcmp(uri,"about:blank") || !strcmp(uri,"about:srcdoc"))) return 0;
    webkit_policy_decision_ignore(decision);
    return 1;
}

static void received(Ptr sender, Ptr result, Ptr data) {
    (void)sender; (void)data;
    Ptr value = webkit_javascript_result_get_js_value(result);
    char *raw = value && jsc_value_is_string(value) ? jsc_value_to_string(value) : NULL;
    if (!raw || !event(raw)) gtk_main_quit();
    g_free(raw);
}

static int pump(Ptr data) {
    (void)data;
    char *command = next();
    if (command) {
        webkit_web_view_evaluate_javascript(view, command, -1, NULL, NULL, NULL, NULL, NULL);
        release(command);
    }
    return 0;
}

void vd_ext_signal(void) {
    g_idle_add(pump,NULL);
}

static void install_filter(Ptr store, Ptr result, Ptr data) {
    (void)data;
    Ptr filter = webkit_user_content_filter_store_save_finish(store,result,NULL);
    if (!filter) {
        gtk_main_quit();
        return;
    }
    webkit_user_content_manager_add_filter(manager,filter);
    webkit_web_view_load_html(view,host,NULL);
    gtk_widget_show_all(window);
}

int vd_ext_run(const char *trusted, const char *rules, const char *directory,
               vd_next_fn take, vd_release_fn drop, vd_event_fn notify) {
    host=trusted; next=take; release=drop; event=notify;
    // Do not run extension code in a privileged/non-sandboxed browser.
    if (!geteuid()) return 1;
    Ptr lib = dlopen("libwebkit2gtk-4.1.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!lib) return 1;
#define LOAD(result,name,args) if (!(name = (result (*) args)dlsym(lib,#name))) return 1;
    API(LOAD)
#undef LOAD
    if (!gtk_init_check(NULL,NULL)) return 1;
    Ptr context = webkit_web_context_new_ephemeral();
    if (!context) return 1;
    webkit_web_context_set_sandbox_enabled(context,1);
    if (!webkit_web_context_get_sandbox_enabled(context)) return 1;
    view = webkit_web_view_new_with_context(context);
    if (!view || !webkit_web_view_is_ephemeral(view)) return 1;
    Ptr settings = webkit_web_view_get_settings(view);
    webkit_settings_set_enable_webrtc(settings,0);
    webkit_settings_set_enable_media_stream(settings,0);
    webkit_settings_set_enable_dns_prefetching(settings,0);
    webkit_settings_set_enable_html5_local_storage(settings,0);
    webkit_settings_set_javascript_can_open_windows_automatically(settings,0);
    webkit_settings_set_javascript_can_access_clipboard(settings,0);
    webkit_settings_set_allow_file_access_from_file_urls(settings,0);
    webkit_settings_set_allow_universal_access_from_file_urls(settings,0);
    webkit_settings_set_enable_developer_extras(settings,0);
    window = gtk_window_new(0);
    gtk_window_set_title(window,"Videron");
    gtk_window_set_default_size(window,820,570);
    gtk_container_add(window,view);
    gtk_drag_dest_unset(view);
    manager = webkit_web_view_get_user_content_manager(view);
#define LISTEN(obj,key,fn) if (!g_signal_connect_data(obj,key,(Signal)fn,NULL,NULL,0)) return 1
    LISTEN(window,"destroy",close_window);
    LISTEN(view,"web-process-terminated",crashed);
    LISTEN(view,"permission-request",deny_permission);
    LISTEN(view,"run-file-chooser",deny_file);
    LISTEN(view,"context-menu",no_menu);
    LISTEN(view,"script-dialog",deny);
    LISTEN(view,"print",deny);
    LISTEN(view,"decide-policy",decide);
    LISTEN(manager,"script-message-received::videron",received);
#undef LISTEN
    if (!webkit_user_content_manager_register_script_message_handler(manager,"videron")) return 1;
    Ptr store = webkit_user_content_filter_store_new(directory);
    if (!store) return 1;
    Ptr source = g_bytes_new(rules,strlen(rules));
    webkit_user_content_filter_store_save(store,"deny-network",source,NULL,install_filter,NULL);
    g_bytes_unref(source);
    gtk_main();
    return status;
}
